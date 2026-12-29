//! Port of `packages/shared/src/feedbackPrivacy.ts`: redaction of user feedback text.
//!
//! Troubleshooting material for user feedback only; it must never be applied to model requests
//! or authentication payloads.
//!
//! Offsets are byte offsets of the Rust string. Every offset the algorithm stops at is the
//! position of an ASCII character (or the end), so they mark the same places as the UTF-16
//! offsets of the TypeScript.
//!
//! THE PORT'S OWN: [`redact_chat_text`], for a text that goes out to a chat. The original has no
//! such function. [`redact_feedback_text`] is the original's and lets 15 of the 36 forms of a key
//! in the `redact` rows of lanes/t26/status_formatting_probe.out through; the new function passes
//! a text through it first and then cuts, in one scan by hand from left to right:
//! - the value behind a name that announces a key (`CHAT_KEY_NAMES`, or a part that ends in
//!   `pass`), of an option, a variable, a header or a member of JSON, also with escaped quotes;
//! - what stands behind `-p` and `-P`, joined or as the next word;
//! - the key of `name:KEY` behind `-u`, `-U` and a name with `user` in it, and in `name:KEY@host`;
//! - the path of every address with `://`, whole;
//! - THE WHOLE ADDRESS, scheme and host with it, where a label of its host has a known beginning
//!   of a key, 12 letters and digits in a row with both kinds in them, or 32 of any kind; the signs
//!   that join a long name do not count there, and a port is no label;
//! - a word with a known beginning of a key (`KEY_BEGINNINGS`);
//! - a word with the shape of a key: 16 letters, digits and joining signs in a row or 12 letters
//!   and digits alone, with a letter and a digit in them; 32 letters and digits of any kind; 32
//!   signs of base 64 with a capital letter, a small one and a digit.
//!
//! What a shell joins to a quoted value is cut with it (`--auth="a",KEY`); only behind a quoted
//! name or in a list do `,`, `}` and `]` end the value.
//!
//! The mark is the same `[REDACTED]`; the name of an option or a variable stays, the quotes of a
//! cut value go. It cuts all 36 forms. A second pass changes none of the texts of the tables; of
//! 6,000 generated chains of broken signs it changes 6, and in none of them had the first pass
//! left a key: two marks side by side become one (3), the member of a list behind a mark goes (1),
//! the scheme in front of a marked host goes (1), a line break goes (1). A caller passes a text
//! once.
//!
//! WHAT IT CUTS THAT IS NO KEY: a full commit hash, a UUID and any id of 12 or more letters and
//! digits; a path of a file with such an id or with a long name that holds a digit; a long name of
//! a model with a digit; an identifier of 32 or more letters; the path of every link; the whole
//! link where its host holds such an id (a content network's, a container's, a UUID), a word of 32
//! letters, or a name like `sk-learning-docs`; `mkdir -p DIR`, `-p 8080` and `find -print`; the
//! value of `--author`, `--key-file` and `--keyword`; the rest of a line behind `key: ` or
//! `author: `; the word behind `key,`.
//!
//! WHAT STILL PASSES, IT IS NO PROOF THAT NO KEY CAN PASS:
//! - a word that no name announces and no shape shows: a bare password of letters, a sentence like
//!   "the password is WORD", an option that says nothing (`tool -a WORD`);
//! - a value that itself begins with `-` behind an option and a blank, but for its beginning or its
//!   shape: it can be the next option, and cutting it would let that option's own value through;
//! - a bare key that other signs or blanks break up into short pieces;
//! - a key in the host of an address whose beginning alone shows it and holds a capital letter
//!   (`AIza`): [`redact_feedback_text`] writes the host in small letters first;
//! - what follows the comma, `}` or `]` behind the quoted value of a quoted name.
//!
//! ITS TIME, measured by hand in the test build before the host was judged: a run of one word sign costs 265 ms for a million
//! signs, 126 ms of them in [`redact_feedback_text`], and grows with its length; eleven hostile
//! texts cost 9 to 25 times the time for ten times the length, more than the length and less than
//! its square.

use std::sync::LazyLock;

use serde_json::{Map, Value};
use zc_json::number::is_js_whitespace;
use zc_net::url::{Url, decode_uri_component};
use zc_regex::JsRegex;

const REDACTED: &str = "[REDACTED]";

/// The deepest nesting that is scrubbed; anything deeper is replaced as a whole.
const MAX_DEPTH: usize = 32;

const SENSITIVE_KEY_WORDS: [&str; 11] = [
    "password",
    "passwd",
    "passphrase",
    "secret",
    "token",
    "apikey",
    "accesskey",
    "privatekey",
    "authorization",
    "cookie",
    "credential",
];

const DIAGNOSTIC_BODY_KEYS: [&str; 25] = [
    "content",
    "message",
    "messages",
    "prompt",
    "systemprompt",
    "request",
    "response",
    "body",
    "payload",
    "input",
    "output",
    "toolinput",
    "tooloutput",
    "arguments",
    "args",
    "env",
    "environment",
    "headers",
    "text",
    "completion",
    "result",
    "stdout",
    "stderr",
    "data",
    "params",
];

fn regex(pattern: &str, flags: &str) -> JsRegex {
    JsRegex::new(pattern, flags).expect("the redaction patterns are valid JavaScript patterns")
}

static FIELD_KEY_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r#"(?:"((?:\\.|[^"\\])*)"|'([^']*)'|([\w.-]+))\s*[:=]\s*"#,
        "g",
    )
});
static AUTH_HEADER_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"\b((?:Proxy-)?Authorization|Cookie|Set-Cookie)\s*:\s*[^\r\n]+",
        "gi",
    )
});
static PRIVATE_KEY_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?(?:-----END [A-Z0-9 ]*PRIVATE KEY-----|$)",
        "g",
    )
});
static BEARER_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r#"\bBearer\s+[^\s"'\\,;]+"#, "gi"));
static KEY_VALUE_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r#"([\w.-]+)(\s*[=:]\s*)(?:"(?:\\.|[^"\\])*"|'[^']*'|[^\s,;"'<>]+)"#,
        "g",
    )
});
static URL_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r#"\b[a-z][a-z0-9+.-]*:\/\/[^\s"'<>\\]+"#, "gi"));
static USER_PATH_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r#"(?:\/(?:Users|home)\/|[a-z]:\\Users\\)[^\s"'<>]+"#, "gi"));
static EMAIL_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b", "gi"));
static SIGNATURE_PARAM_PATTERN: LazyLock<JsRegex> =
    LazyLock::new(|| regex(r"^(?:.*signature|sig|code)$", "i"));
static SENSITIVE_PATH_SEGMENT_PATTERN: LazyLock<JsRegex> = LazyLock::new(|| {
    regex(
        r"^(?:webhook\w*|(?:password)?reset(?:password)?|invites?|invitations?|callback|downloads?|signed|verify|verification|activate|magiclink)$",
        "",
    )
});

/// `key.replace(/[^a-z0-9]/gi, "")`.
fn normalize_key(key: &str) -> String {
    key.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// `sensitiveKey.test(normalized)` for a normalized (ASCII alphanumeric) key.
fn is_sensitive_key(normalized: &str) -> bool {
    let lower = normalized.to_ascii_lowercase();
    SENSITIVE_KEY_WORDS.iter().any(|word| lower.contains(word))
}

/// `diagnosticBodyKey.test(normalized)` for a normalized key.
fn is_diagnostic_body_key(normalized: &str) -> bool {
    DIAGNOSTIC_BODY_KEYS.contains(&normalized.to_ascii_lowercase().as_str())
}

fn should_redact_key(key: &str, diagnostic: bool) -> bool {
    let normalized = normalize_key(key);
    is_sensitive_key(&normalized) || (diagnostic && is_diagnostic_body_key(&normalized))
}

/// One `key:` / `key=` field found in a text.
struct FieldKey {
    key: String,
    quoted: bool,
    end: usize,
}

// Shares the key decision with JSON objects; fields with quotes, escapes and separators must
// not go through a separate, shorter list.
fn field_keys(text: &str) -> Vec<FieldKey> {
    FIELD_KEY_PATTERN
        .captures_iter(text)
        .map(|captures| {
            let double = captures.get(1).map(|m| m.as_str());
            let single = captures.get(2).map(|m| m.as_str());
            let bare = captures.get(3).map(|m| m.as_str());
            let mut key = double.or(single).or(bare).unwrap_or("").to_owned();
            if let Some(raw) = double {
                // When it cannot be decoded, the literal key name is still checked.
                if let Ok(decoded) = serde_json::from_str::<String>(&format!("\"{raw}\"")) {
                    key = decoded;
                }
            }
            FieldKey {
                key,
                quoted: bare.is_none(),
                end: captures.whole().end(),
            }
        })
        .collect()
}

fn should_redact_url_path(url: &Url, diagnostic: bool) -> bool {
    if diagnostic
        || !url.username().is_empty()
        || !url.password().is_empty()
        || url.hostname() == "hooks.slack.com"
    {
        return true;
    }
    // The object path of a signed download may be a credential too; this must be decided
    // before the query is removed.
    if url.query_pairs().iter().any(|(key, _)| {
        should_redact_key(key, false) || SIGNATURE_PARAM_PATTERN.is_match(&normalize_key(key))
    }) {
        return true;
    }
    match decode_uri_component(url.pathname()) {
        Some(decoded) => decoded.split('/').any(|segment| {
            let normalized = normalize_key(segment);
            is_sensitive_key(&normalized)
                || SENSITIVE_PATH_SEGMENT_PATTERN.is_match(&normalized.to_lowercase())
        }),
        // A path that cannot be decoded cannot be shown to be safe; this keeps encoded forms
        // from slipping past the checks.
        None => true,
    }
}

fn redact_url(raw: &str, diagnostic: bool) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return REDACTED.to_owned();
    };
    // URL credentials are not only in the userinfo and query: webhooks and reset links often
    // put the secret in the path.
    if should_redact_url_path(&url, diagnostic)
        && !url.pathname().is_empty()
        && url.pathname() != "/"
    {
        url.set_path(&format!("/{REDACTED}"));
    }
    url.set_credentials("", "");
    url.set_query(None);
    url.set_fragment(None);
    url.href()
}

fn redact_values(text: &str, diagnostic: bool) -> String {
    let result = AUTH_HEADER_PATTERN.replace(text, &format!("$1: {REDACTED}"));
    let result = PRIVATE_KEY_PATTERN.replace(&result, REDACTED);
    let result = BEARER_PATTERN.replace(&result, &format!("Bearer {REDACTED}"));
    let result = KEY_VALUE_PATTERN.replace_with(&result, |captures| {
        let key = captures.get(1).map(|m| m.as_str()).unwrap_or("");
        let separator = captures.get(2).map(|m| m.as_str()).unwrap_or("");
        if should_redact_key(key, false) {
            format!("{key}{separator}{REDACTED}")
        } else {
            captures.whole().as_str().to_owned()
        }
    });
    let result = URL_PATTERN.replace_with(&result, |captures| {
        redact_url(captures.whole().as_str(), diagnostic)
    });
    let result = USER_PATH_PATTERN.replace(&result, "[USER_PATH]");
    if diagnostic {
        EMAIL_PATTERN.replace(&result, "[EMAIL]")
    } else {
        result
    }
}

fn scrub_value(value: &Value, diagnostic: bool, depth: usize) -> Value {
    if depth > MAX_DEPTH {
        return Value::String(REDACTED.to_owned());
    }
    match value {
        // A string may also hold a log prefix or several JSON fragments, so it goes through the
        // same complete redaction path.
        Value::String(text) => Value::String(redact_text(text, diagnostic, depth + 1)),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| scrub_value(item, diagnostic, depth + 1))
                .collect(),
        ),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                let scrubbed = if should_redact_key(key, diagnostic) {
                    Value::String(REDACTED.to_owned())
                } else {
                    scrub_value(item, diagnostic, depth + 1)
                };
                out.insert(key.clone(), scrubbed);
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn redact_plain_text(text: &str, diagnostic: bool) -> String {
    redact_values(text, diagnostic)
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .map(|line| {
            // The length and line boundaries of unstructured text are unreliable; a line whose
            // known sensitive field cannot be parsed safely is dropped.
            let unsafe_line = field_keys(line).iter().any(|field| {
                should_redact_key(&field.key, diagnostic)
                    && (field.quoted || diagnostic || !line[field.end..].starts_with(REDACTED))
            });
            if unsafe_line { REDACTED } else { line }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn json_fragment_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut nesting = 0usize;
    let mut quoted = false;
    let mut escaped = false;
    for (index, &character) in bytes.iter().enumerate().skip(start) {
        if quoted {
            if escaped {
                escaped = false;
            } else if character == b'\\' {
                escaped = true;
            } else if character == b'"' {
                quoted = false;
            }
        } else if character == b'"' {
            quoted = true;
        } else if character == b'{' || character == b'[' {
            nesting += 1;
        } else if character == b'}' || character == b']' {
            // `start` holds an opener, so the count is at least 1 here and returns when it
            // reaches 0: it never goes below 0.
            nesting = nesting.saturating_sub(1);
            if nesting == 0 {
                return index + 1;
            }
        }
    }
    text.len()
}

fn parse_json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

fn redact_text(text: &str, diagnostic: bool, depth: usize) -> String {
    if depth > MAX_DEPTH {
        return REDACTED.to_owned();
    }
    if let Some(parsed) = parse_json(text)
        && (parsed.is_object() || parsed.is_array())
    {
        return zc_json::stringify::to_string(&scrub_value(&parsed, diagnostic, depth + 1));
    }
    // A mixed log goes on fragment by fragment; cleaning only the last parsable JSON is not
    // enough. Private keys and ordinary credentials may span lines or contain brackets, so the
    // whole text is cleaned first, before any fragment split leaves the second half of a value.
    let source = redact_values(text, diagnostic);
    let bytes = source.as_bytes();
    let mut chunks: Vec<String> = Vec::new();
    let mut cursor = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        // Byte comparison: the cursor steps over single bytes, so `index` may sit inside a
        // multi-byte character, where a `str` slice would panic.
        if bytes[index..].starts_with(REDACTED.as_bytes()) {
            index += REDACTED.len();
            continue;
        }
        if bytes[index] != b'{' && bytes[index] != b'[' {
            index += 1;
            continue;
        }
        let prefix = &source[cursor..index];
        let mut end = json_fragment_end(&source, index);
        let line_prefix = &prefix[prefix.rfind('\n').map_or(0, |at| at + 1)..];
        let sensitive_value = field_keys(line_prefix)
            .iter()
            .any(|field| should_redact_key(&field.key, diagnostic));
        if sensitive_value {
            // An ordinary field value may mix text and objects; deleting only the object would
            // leave the tail of the line.
            end = source[end..]
                .find('\n')
                .map_or(source.len(), |offset| end + offset);
        }
        let fragment = &source[index..end];
        chunks.push(redact_plain_text(prefix, diagnostic));
        match parse_json(fragment) {
            Some(parsed) => chunks.push(if sensitive_value {
                REDACTED.to_owned()
            } else {
                zc_json::stringify::to_string(&scrub_value(&parsed, diagnostic, depth + 1))
            }),
            None => {
                // A multi-line or truncated object must not lose only the line of its key name,
                // or the value on the next line still leaks.
                let any_sensitive = sensitive_value
                    || field_keys(fragment)
                        .iter()
                        .any(|field| should_redact_key(&field.key, diagnostic));
                chunks.push(if any_sensitive {
                    REDACTED.to_owned()
                } else {
                    redact_plain_text(fragment, diagnostic)
                });
            }
        }
        cursor = end;
        index = end;
    }
    chunks.push(redact_plain_text(&source[cursor..], diagnostic));
    chunks.concat()
}

/// The options of [`redact_feedback_text`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RedactFeedbackTextOptions {
    /// Diagnostic material: also hides message bodies, unknown URL paths and email addresses.
    pub diagnostic: Option<bool>,
}

/// Redacts credentials, private keys, user paths and (for diagnostics) bodies from a feedback
/// text.
pub fn redact_feedback_text(text: &str, options: RedactFeedbackTextOptions) -> String {
    redact_text(text, options.diagnostic == Some(true), 0)
}

/// Redacts a text that goes out to a chat. The original has no such function: it is
/// [`redact_feedback_text`] and then a scan that cuts what that lets through. The file's header
/// says what is cut besides keys and what still passes.
pub fn redact_chat_text(text: &str) -> String {
    let text = redact_feedback_text(text, RedactFeedbackTextOptions::default());
    ChatScan::new(&text).run()
}

/// A name that holds one of these announces a key.
const CHAT_KEY_NAMES: [&str; 13] = [
    "key",
    "token",
    "secret",
    "password",
    "passwd",
    "passphrase",
    "passcode",
    "pwd",
    "auth",
    "cred",
    "bearer",
    "cookie",
    "signature",
];

/// How known keys begin.
const KEY_BEGINNINGS: [&str; 32] = [
    "sk-",
    "sk_",
    "pk_",
    "rk_",
    "whsec_",
    "ghp_",
    "gho_",
    "ghu_",
    "ghs_",
    "ghr_",
    "github_pat_",
    "glpat-",
    "xoxa-",
    "xoxb-",
    "xoxp-",
    "xoxr-",
    "xoxs-",
    "xapp-",
    "AKIA",
    "ASIA",
    "AIza",
    "ya29.",
    "hf_",
    "npm_",
    "pypi-",
    "gsk_",
    "xai-",
    "dop_v1_",
    "shpat_",
    "SG.",
    "eyJ",
    "AGE-SECRET-KEY-",
];

/// The signs of a key that must stand behind a known beginning.
const SIGNS_BEHIND_A_BEGINNING: usize = 8;
/// The shortest run of [`is_joined_sign`] with a letter and a digit that is taken for a key.
const JOINED_RUN: usize = 16;
/// The shortest run of letters and digits alone, with both in it, that is taken for a key.
const UNBROKEN_RUN: usize = 12;
/// The shortest run of letters and digits of any kind, or of base 64, that is taken for a key.
const LONG_RUN: usize = 32;

fn is_joined_sign(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"_-+~%".contains(&byte)
}

fn is_name_sign(sign: char) -> bool {
    sign.is_ascii_alphanumeric() || "_.-".contains(sign)
}

/// Whether a word of the scan ends in front of this character.
fn ends_word(sign: char) -> bool {
    is_js_whitespace(sign) || "\"'`\\,;&|()<>{}[]".contains(sign)
}

/// Whether an address ends in front of this character.
fn ends_address(sign: char) -> bool {
    is_js_whitespace(sign) || "\"'`<>\\".contains(sign)
}

fn announces_key(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    CHAT_KEY_NAMES.iter().any(|word| name.contains(word))
        || name
            .split(['_', '-', '.'])
            .any(|part| part.ends_with("pass") || part == "passin" || part == "passout")
}

/// Where the first run that looks like a key begins. In a name only a known beginning and an
/// unbroken run count, because a long name is joined by signs.
fn key_run(word: &[u8], in_name: bool) -> Option<usize> {
    let mut joined = (0, false, false);
    let mut unbroken = (0, false, false);
    let mut base = (0, false, false, false);
    for (index, &byte) in word.iter().enumerate() {
        let (letter, digit) = (byte.is_ascii_alphabetic(), byte.is_ascii_digit());
        if index == 0 || !word[index - 1].is_ascii_alphanumeric() {
            let known = KEY_BEGINNINGS.iter().any(|beginning| {
                word[index..]
                    .strip_prefix(beginning.as_bytes())
                    .and_then(|rest| rest.get(..SIGNS_BEHIND_A_BEGINNING))
                    .is_some_and(|signs| {
                        signs
                            .iter()
                            .all(|&sign| is_joined_sign(sign) || b"./=".contains(&sign))
                    })
            });
            if known {
                return Some(index);
            }
        }
        if letter || digit {
            unbroken = (unbroken.0, unbroken.1 || letter, unbroken.2 || digit);
            let length = index + 1 - unbroken.0;
            if length >= LONG_RUN || (length >= UNBROKEN_RUN && unbroken.1 && unbroken.2) {
                return Some(unbroken.0);
            }
        } else {
            unbroken = (index + 1, false, false);
        }
        if in_name {
            continue;
        }
        if is_joined_sign(byte) {
            joined = (joined.0, joined.1 || letter, joined.2 || digit);
            if index + 1 - joined.0 >= JOINED_RUN && joined.1 && joined.2 {
                return Some(joined.0);
            }
        } else {
            joined = (index + 1, false, false);
        }
        if letter || digit || b"+/=".contains(&byte) {
            base.1 |= byte.is_ascii_uppercase();
            base.2 |= byte.is_ascii_lowercase();
            base.3 |= digit;
            // `=` fills up the end of a key; anywhere else it stands behind a name.
            let filling = byte == b'=' && word[index..].iter().take(3).all(|&sign| sign == b'=');
            let length = index + 1 - base.0 + if filling { word.len() - index - 1 } else { 0 };
            if length >= LONG_RUN && base.1 && base.2 && base.3 && (byte != b'=' || filling) {
                return Some(base.0);
            }
            if byte == b'=' {
                base = (index + 1, false, false, false);
            }
        } else {
            base = (index + 1, false, false, false);
        }
    }
    None
}

/// Whether a label of the host looks like a key, judged like a name: the labels of an ordinary
/// host are joined by signs too. `address` begins behind `://`; a port is no label.
fn host_holds_key(address: &str) -> bool {
    let authority = address.split(['/', '?', '#']).next().unwrap_or_default();
    let host = authority.rsplit('@').next().unwrap_or_default();
    let host = match host.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => host,
    };
    host.split('.')
        .any(|label| key_run(label.as_bytes(), true).is_some())
}

/// A quote with the number of backslashes in front of it.
#[derive(Clone, Copy)]
struct Quote {
    sign: u8,
    depth: usize,
}

impl Quote {
    fn is_closed_by(self, other: Quote) -> bool {
        self.sign == other.sign && other.depth <= self.depth
    }
}

/// Where the value behind a name begins.
struct ValueStart {
    at: usize,
    /// The value goes to the end of its line, not to the end of its word.
    line: bool,
    /// The quote that stood open around the name is closed in front of the value.
    closed: bool,
}

/// One pass over a text from left to right. Every offset is that of an ASCII character, of the
/// character behind one or of the end, so a cut never falls inside a character.
struct ChatScan<'a> {
    text: &'a str,
    bytes: &'a [u8],
    at: usize,
    /// What stands in front of this offset is written.
    kept: usize,
    out: String,
    open: Option<Quote>,
    /// The key behind the colon of `name:KEY`, until the scan reaches it.
    pending: Option<(usize, usize)>,
    /// In front of this offset no value of a user's name holds a colon: a value is read once.
    no_colon: usize,
}

impl<'a> ChatScan<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            at: 0,
            kept: 0,
            out: String::with_capacity(text.len()),
            open: None,
            pending: None,
            no_colon: 0,
        }
    }

    fn run(mut self) -> String {
        while self.at < self.bytes.len() {
            if let Some((start, end)) = self.pending
                && self.at >= start
            {
                self.pending = None;
                if self.at < end {
                    self.cut(self.at, end);
                }
            } else if self.mark_at(self.at) {
                self.at += REDACTED.len();
            } else if let Some((quote, end)) = self.quote_at(self.at) {
                self.pass_quote(quote, end);
            } else {
                let end = self.end_of_run(self.at, ends_word);
                if end > self.at {
                    self.word(end);
                } else {
                    self.at = self.behind_sign(self.at);
                }
            }
        }
        self.out.push_str(&self.text[self.kept..]);
        self.out
    }

    fn cut(&mut self, start: usize, end: usize) {
        self.out.push_str(&self.text[self.kept..start]);
        self.out.push_str(REDACTED);
        self.kept = end;
        self.at = end;
    }

    fn mark_at(&self, at: usize) -> bool {
        self.bytes[at..].starts_with(REDACTED.as_bytes())
    }

    fn sign_at(&self, at: usize) -> Option<char> {
        self.text[at..].chars().next()
    }

    /// Behind the character at `at`, behind all of them where it is a backslash.
    fn behind_sign(&self, at: usize) -> usize {
        if self.bytes[at] == b'\\' {
            return at + self.backslashes(at);
        }
        at + self.sign_at(at).map_or(1, char::len_utf8)
    }

    fn backslashes(&self, at: usize) -> usize {
        self.bytes[at..]
            .iter()
            .take_while(|&&byte| byte == b'\\')
            .count()
    }

    /// The offset of the first character that `ends` takes, never behind the pending key.
    fn end_of_run(&self, from: usize, ends: fn(char) -> bool) -> usize {
        let end = self.text[from..]
            .find(ends)
            .map_or(self.bytes.len(), |length| from + length);
        self.pending.map_or(end, |(start, _)| end.min(start))
    }

    /// The quote at `at` with its backslashes, and the offset behind it.
    fn quote_at(&self, at: usize) -> Option<(Quote, usize)> {
        let depth = self.backslashes(at);
        let sign = *self.bytes.get(at + depth)?;
        b"\"'`"
            .contains(&sign)
            .then_some((Quote { sign, depth }, at + depth + 1))
    }

    /// An apostrophe inside a word is no quote.
    fn is_apostrophe(&self, quote: Quote, end: usize) -> bool {
        quote.sign == b'\''
            && quote.depth == 0
            && end >= 2
            && self.bytes[end - 2].is_ascii_alphabetic()
            && self.bytes.get(end).is_some_and(u8::is_ascii_alphabetic)
    }

    fn pass_quote(&mut self, quote: Quote, end: usize) {
        self.at = end;
        match self.open {
            Some(open) if open.is_closed_by(quote) => self.open = None,
            None if !self.is_apostrophe(quote, end) => self.open = Some(quote),
            _ => {}
        }
    }

    /// Behind the quote that closes `quote`; the end of the text where none does.
    fn behind_closing(&self, from: usize, quote: Quote) -> usize {
        let mut depth = 0;
        for (index, &byte) in self.bytes.iter().enumerate().skip(from) {
            if byte == b'\\' {
                depth += 1;
                continue;
            }
            if quote.is_closed_by(Quote { sign: byte, depth }) {
                return index + 1;
            }
            depth = 0;
        }
        self.bytes.len()
    }

    fn word(&mut self, end: usize) {
        let start = self.at;
        let word = &self.text[start..end];
        if word.len() > 2 && (word.starts_with("-p") || word.starts_with("-P")) {
            let behind = self.end_of_shell_word(start + 2);
            self.cut(start + 2, behind);
            // `-password KEY`: the name may be a whole one.
            if behind == end && announces_key(word) {
                self.cut_value(end, true);
            }
            return;
        }
        if word.len() > 2 && (word.starts_with("-u") || word.starts_with("-U")) {
            self.expect_key_of_user(start + 2, false);
        }
        let last_at = word.rfind('@').map(|at| start + at);
        let mut name = start;
        for (offset, byte) in word.bytes().enumerate() {
            if byte != b'=' && byte != b':' {
                continue;
            }
            let separator = start + offset;
            if self.pending_inside(separator) {
                // The word ends in front of the key: it is read again up to there.
                return;
            }
            if self.text[separator..].starts_with("://") {
                self.address(separator);
                return;
            }
            if self.named_value(name, separator) {
                return;
            }
            if let Some(at) = last_at
                && byte == b':'
                && at > separator + 1
            {
                self.cut_shape(separator);
                self.cut(separator + 1, at);
                return;
            }
            name = separator + 1;
        }
        if self.pending_inside(end) || self.named_value(name, end) {
            return;
        }
        if !self.pending_inside(end) {
            self.cut_shape(end);
            self.at = end;
        }
    }

    fn pending_inside(&self, end: usize) -> bool {
        self.pending.is_some_and(|(start, _)| start < end)
    }

    /// Cuts a key by its beginning or its shape out of the word from here to `end`: the whole
    /// word, but for a name in front of `=`.
    fn cut_shape(&mut self, end: usize) {
        let word = &self.bytes[self.at..end];
        if let Some(run) = key_run(word, false) {
            let name = word[..run].iter().rposition(|&byte| byte == b'=');
            self.cut(self.at + name.map_or(0, |at| at + 1), end);
        }
    }

    /// The name from `start` to `end`: cuts its value where the name announces a key.
    fn named_value(&mut self, start: usize, end: usize) -> bool {
        let whole = &self.text[start..end];
        let option = start == self.at && whole.starts_with('-');
        let name = whole
            .rsplit(|sign| !is_name_sign(sign))
            .next()
            .unwrap_or_default();
        if announces_key(name) || (option && (whole == "-p" || whole == "-P")) {
            return self.cut_value(end, option);
        }
        let names_user = (option && (whole == "-u" || whole == "-U"))
            || name.to_ascii_lowercase().contains("user");
        if names_user && let Some(value) = self.value_behind(end, option) {
            self.expect_key_of_user(value.at, value.line);
        }
        false
    }

    /// Cuts the value behind the name that ends at `name_end`.
    fn cut_value(&mut self, name_end: usize, option: bool) -> bool {
        let Some(value) = self.value_behind(name_end, option) else {
            return false;
        };
        let open = self.open;
        if value.closed {
            self.open = None;
        }
        let end = self.end_of_value(value.at, value.line);
        if end == value.at {
            self.open = open;
            return false;
        }
        if self.at < name_end {
            self.cut_name(name_end);
        }
        let inner = self
            .quote_at(value.at)
            .map_or(value.at, |(_, behind)| behind);
        let rest = &self.text[inner..end];
        if let Some(rest) = rest.strip_prefix(REDACTED)
            && rest.bytes().all(|byte| b"\\\"'`".contains(&byte))
        {
            self.at = end;
        } else {
            self.cut(value.at, end);
        }
        true
    }

    /// The word up to the end of a name whose value is cut: what stands in front of the name can
    /// be a key by its shape, and the name itself by its beginning or as an unbroken run.
    fn cut_name(&mut self, name_end: usize) {
        let word = &self.bytes[self.at..name_end];
        let name = word
            .iter()
            .rposition(|&byte| byte == b'=' || byte == b':')
            .map_or(0, |at| at + 1);
        if key_run(&word[..name], false).is_some() || key_run(&word[name..], true).is_some() {
            self.cut(self.at, name_end);
        }
    }

    /// Where the value behind a name begins. Between them may stand the closing quote of the name,
    /// blanks and one of `=`, `:` and `,`; for an option a blank is enough.
    fn value_behind(&self, name_end: usize, option: bool) -> Option<ValueStart> {
        let mut at = name_end;
        let mut closed = false;
        if let Some((quote, end)) = self.quote_at(at) {
            let closes = self.open.is_some_and(|open| open.is_closed_by(quote))
                && self
                    .sign_at(end)
                    .is_none_or(|sign| is_js_whitespace(sign) || ",:=]})".contains(sign));
            if option && !closes {
                return Some(ValueStart {
                    at,
                    line: false,
                    closed,
                });
            }
            at = end;
            // A quote of a deeper level leaves the one around it open.
            closed = self.open.is_some_and(|open| open.is_closed_by(quote));
        }
        while self.bytes.get(at) == Some(&b']') {
            at += 1;
        }
        let behind_blanks = self.behind_blanks(at);
        let blank = behind_blanks > at;
        at = behind_blanks;
        let separator = self
            .bytes
            .get(at)
            .copied()
            .filter(|byte| b"=:,".contains(byte));
        if separator.is_some() {
            at += 1;
        } else if !(option && blank) {
            return None;
        }
        let assigns = separator.is_some_and(|byte| byte != b',');
        while assigns && self.bytes.get(at).is_some_and(|byte| b"=:>".contains(byte)) {
            at += 1;
        }
        let start = self.behind_blanks(at);
        let first = self.sign_at(start)?;
        let quote = self.quote_at(start);
        let inner = quote.map_or(start, |(_, end)| end);
        // The next option is no value: cutting it would let that option's own value through.
        if !assigns && self.bytes.get(inner) == Some(&b'-') {
            return None;
        }
        Some(ValueStart {
            at: start,
            line: separator == Some(b':')
                && start > at
                && quote.is_none()
                && !"[{(".contains(first),
            closed,
        })
    }

    /// Behind blanks, line breaks and the backslash in front of a line break.
    fn behind_blanks(&self, mut at: usize) -> usize {
        while let Some(sign) = self.sign_at(at) {
            let continues =
                sign == '\\' && matches!(self.bytes.get(at + 1), Some(&(b'\n' | b'\r')));
            if !continues && !is_js_whitespace(sign) {
                break;
            }
            at += sign.len_utf8();
        }
        at
    }

    fn end_of_value(&self, at: usize, line: bool) -> usize {
        if line {
            return self.end_of_line_value(at);
        }
        if let Some((quote, inner)) = self.quote_at(at) {
            let end = self.behind_closing(inner, quote);
            return if self.member_ends(at, end) || self.structure_goes_on(end) {
                end
            } else {
                self.end_of_shell_word(end)
            };
        }
        if self.mark_at(at) {
            let end = at + REDACTED.len();
            return if self.structure_goes_on(end) {
                end
            } else {
                self.end_of_shell_word(end)
            };
        }
        // Nothing tells where a list or an object in a broken text ends.
        if matches!(self.bytes.get(at), Some(&(b'[' | b'{' | b'('))) {
            return self.bytes.len();
        }
        self.end_of_shell_word(at)
    }

    /// Whether the quoted value from `at` to `end` is a member of a list or of an object that ends
    /// there. What stands in front of it says so: a comma, or a quoted name. Behind a bare name a
    /// shell joins the tail to the value, and only a comma in front of a blank ends it.
    fn member_ends(&self, at: usize, end: usize) -> bool {
        let is_blank = |sign: char| is_js_whitespace(sign) || sign == '\\';
        let front = self.text[self.at..at].trim_end_matches(is_blank);
        let name = front.trim_end_matches(|sign| is_blank(sign) || "=:>]".contains(sign));
        let behind = self.bytes.get(end).copied();
        if front.ends_with(',') {
            behind.is_some_and(|byte| b",:}]".contains(&byte))
        } else if name.len() < front.len() && name.ends_with(['"', '\'', '`']) {
            behind.is_some_and(|byte| b",}]".contains(&byte))
        } else {
            behind == Some(b',') && self.sign_at(end + 1).is_none_or(is_js_whitespace)
        }
    }

    /// Whether a value is followed by the text around it and not by the rest of a key: closing
    /// brackets, and then the end of the word or the next member of an object.
    fn structure_goes_on(&self, mut at: usize) -> bool {
        while matches!(self.bytes.get(at), Some(&(b'}' | b']'))) {
            at += 1;
        }
        let Some(sign) = self.sign_at(at) else {
            return true;
        };
        if sign == ',' {
            let name = self.quote_at(at + 1);
            return name.is_some_and(|(open, start)| {
                let length = self.text[start..]
                    .find(|sign| !is_name_sign(sign))
                    .unwrap_or_default();
                self.quote_at(start + length).is_some_and(|(quote, end)| {
                    open.is_closed_by(quote) && self.bytes.get(end) == Some(&b':')
                })
            });
        }
        is_js_whitespace(sign)
            || self
                .quote_at(at)
                .is_some_and(|(quote, _)| self.open.is_some_and(|open| open.is_closed_by(quote)))
    }

    /// The end of the line, or the quote that closes the one around the name.
    fn end_of_line_value(&self, mut at: usize) -> usize {
        while let Some(&byte) = self.bytes.get(at) {
            if byte == b'\n' || byte == b'\r' {
                break;
            }
            if let Some((quote, end)) = self.quote_at(at) {
                if self.open.is_some_and(|open| open.is_closed_by(quote))
                    && !self.is_apostrophe(quote, end)
                {
                    break;
                }
                at = end;
            } else {
                at = self.behind_sign(at);
            }
        }
        at
    }

    /// The end of a word as a shell reads it, its quoted parts and escaped blanks included. The
    /// quote that closes the one around the word ends it.
    fn end_of_shell_word(&self, mut at: usize) -> usize {
        while let Some(sign) = self.sign_at(at) {
            if is_js_whitespace(sign) || ";|&<>()".contains(sign) {
                break;
            }
            if let Some((quote, inner)) = self.quote_at(at) {
                if self.open.is_some_and(|open| open.is_closed_by(quote)) {
                    break;
                }
                at = self.behind_closing(inner, quote);
            } else if sign == '\\' {
                at = self.behind_sign(at);
                at += self.sign_at(at).map_or(0, char::len_utf8);
            } else {
                at += sign.len_utf8();
            }
        }
        at
    }

    /// Remembers the key of a value `name:KEY`; the scan goes on over the name.
    fn expect_key_of_user(&mut self, at: usize, line: bool) {
        if self.pending.is_some() || at < self.no_colon {
            return;
        }
        let mut end = self.end_of_value(at, line);
        self.no_colon = end;
        let mut inner = at;
        if let Some((quote, behind)) = self.quote_at(at) {
            inner = behind;
            // The closing quote stays behind the mark.
            if end > inner && self.bytes[end - 1] == quote.sign {
                end -= 1;
                while end > inner && self.bytes[end - 1] == b'\\' {
                    end -= 1;
                }
            }
        }
        while let Some(colon) = self.text[inner..end].find(':').map(|at| inner + at) {
            if self.text[colon..].starts_with("://") {
                // The scan cuts an address by the address's own rule, its port is no key.
                inner = self.text[colon..end]
                    .find(ends_address)
                    .map_or(end, |length| colon + length);
                continue;
            }
            if colon + 1 < end {
                self.pending = Some((colon + 1, end));
            }
            return;
        }
    }

    /// An address keeps its scheme, its host and its port, and nothing where a label of its host
    /// looks like a key; `colon` is the one behind the scheme.
    fn address(&mut self, colon: usize) {
        let authority = colon + "://".len();
        // The host is judged as it stands, also where a pending key begins inside the address.
        let whole = self.text[authority..]
            .find(ends_address)
            .map_or(self.bytes.len(), |length| authority + length);
        if host_holds_key(&self.text[authority..whole]) {
            let start = self.at;
            let scheme = self.text[start..colon]
                .rsplit(|sign: char| !sign.is_ascii_alphanumeric() && !"+.-".contains(sign))
                .next()
                .map_or(start, |scheme| colon - scheme.len());
            self.cut_shape(scheme);
            if scheme > start && self.kept == scheme {
                // What stands in front is cut too: one mark is enough for both.
                self.kept = whole;
                self.at = whole;
            } else {
                self.cut(scheme, whole);
            }
            return;
        }
        self.cut_shape(colon);
        // A pending key ends a run in front of it, and it may begin in front of the authority.
        let end = self.end_of_run(authority, ends_address).max(authority);
        let path = self.text[authority..end]
            .find(['/', '?', '#'])
            .map_or(end, |at| authority + at);
        if let Some(at) = self.text[authority..path].rfind('@') {
            self.out.push_str(&self.text[self.kept..authority]);
            self.kept = authority + at + 1;
        }
        let rest = &self.text[path..end];
        if !rest.is_empty() && rest != "/" && rest.strip_prefix('/') != Some(REDACTED) {
            self.out.push_str(&self.text[self.kept..path]);
            self.out.push('/');
            self.out.push_str(REDACTED);
            self.kept = end;
        }
        self.at = end;
    }
}

#[cfg(test)]
mod chat_tests {
    use serde_json::Value;

    use super::*;

    const RECORD: &str = include_str!("../../../lanes/t26/status_formatting_probe.out");
    /// The invented key of the record.
    const KEY: &str = "Invented1234567890abcdefKEY";
    /// An invented key that no shape shows: a rule must find it by what stands around it.
    const WORD: &str = "InventedWord";

    /// The forms of run 37 with their texts.
    fn forms() -> Vec<(String, String)> {
        let rows: Vec<(String, String)> = RECORD
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
            .filter(|row| row["kind"] == "redact" && row["form"] != "plain")
            .map(|row| {
                let member = |name: &str| row[name].as_str().expect("a text").to_owned();
                (member("form"), member("text"))
            })
            .collect();
        assert_eq!(rows.len(), 36);
        rows
    }

    /// Further forms of the rules, each over [`WORD`] or a key of its own.
    fn further_forms() -> Vec<(&'static str, String, &'static str)> {
        let by_word = [
            (
                "option, double quotes",
                "tool --password \"first WORD\" run",
            ),
            ("option, single quotes", "tool --password 'first WORD' run"),
            ("option, line continued", "tool --password \\\n  WORD run"),
            ("option, a tail", "tool --auth=first,WORD run"),
            ("mark, a tail", "tool --token=first,WORD run"),
            ("mark, a quoted tail", "tool --token=first' WORD' run"),
            (
                "mark, a quoted tail in a list",
                "tool --token=first,\"a WORD\" run",
            ),
            (
                "mark, a tail behind a bracket",
                "tool --token=[REDACTED]}WORD run",
            ),
            ("option, quoted parts", "tool --auth=first' WORD'\"x\" run"),
            ("option, one dash", "tool -password WORD run"),
            ("option behind an option", "tool --no-auth --token WORD"),
            (
                "option, a quote that never closes",
                "tool --token \"first WORD",
            ),
            ("argument list", r#"["tool","--password","WORD"]"#),
            ("argument list, -p", r#"["tool","-p","WORD"]"#),
            ("header, a line", "x-key: first WORD\nnext"),
            ("header, a quote", "curl -H \"x-key: first WORD\" next"),
            ("member auth", r#"{"auth":"first WORD","n":1}"#),
            ("member keys, a list", r#"say {"keys":["first", "WORD"]}"#),
            ("variable, blanks", "pwd = WORD"),
            ("variable MYSQL_PASS", "MYSQL_PASS=WORD tool"),
            ("-p, quoted", "tool -p \"first WORD\" run"),
            ("-p, joined and quoted", "tool -p' WORD' run"),
            ("-P", "tool -P WORD run"),
            ("-u, joined", "curl -uname:WORD run"),
            ("-U", "curl -U name:WORD run"),
            (
                "--proxy-user, quoted",
                "curl --proxy-user \"name:first WORD\" run",
            ),
            ("member user", r#"{"user":"name:WORD"}"#),
            ("name and key at a host", "copy name:WORD@host.example.test"),
            ("path of an address", "open https://host.example.test/WORD"),
            (
                "address behind a line",
                "x_https://name:WORD@host.example.test/a",
            ),
            ("beginning sk_", "echo sk_WORD"),
            ("beginning hf_", "echo see:hf_WORD"),
        ];
        let mut forms: Vec<(&'static str, String, &'static str)> = by_word
            .into_iter()
            .map(|(form, text)| (form, text.replace("WORD", WORD), WORD))
            .collect();
        for (form, key) in [
            ("16 signs", "invented-word-01"),
            ("12 signs", "inventedwo01"),
            ("32 letters", "inventedwordinventedwordinvented"),
            ("base 64", "AbCdE1fGh/AbCdE2fGh/AbCdE3fGh/AbCdE4fGh"),
        ] {
            forms.push((form, format!("echo {key} run"), key));
        }
        forms
    }

    /// Texts without a key, each with its answer: what is cut besides keys.
    const PLAIN: [(&str, &str); 28] = [
        (
            "The build is done, 5 tests passed.",
            "The build is done, 5 tests passed.",
        ),
        ("ls -l | wc -l", "ls -l | wc -l"),
        ("src/bots/status.rs", "src/bots/status.rs"),
        ("head -n 5 notes.txt", "head -n 5 notes.txt"),
        ("tool --model small-2 run", "tool --model small-2 run"),
        ("2026-12-29", "2026-12-29"),
        ("2026-12-29T05:36:07.693Z", "2026-12-29T05:36:07.693Z"),
        ("version 1.26.15", "version 1.26.15"),
        ("commit c5491827", "commit c5491827"),
        ("don't stop, it's fine", "don't stop, it's fine"),
        ("host.example.test:8080", "host.example.test:8080"),
        (
            "Edit [in_progress]: src/main.rs",
            "Edit [in_progress]: src/main.rs",
        ),
        ("npm run build && npm test", "npm run build && npm test"),
        ("the key is in the drawer", "the key is in the drawer"),
        ("a@example.test", "a@example.test"),
        ("LANG=C sort \"a b.txt\"", "LANG=C sort \"a b.txt\""),
        ("https://docs.example.test/", "https://docs.example.test/"),
        (
            "commit 0123456789abcdef0123456789abcdef01234567",
            "commit [REDACTED]",
        ),
        ("run 00000000-0000-4000-8000-00000000000a", "run [REDACTED]"),
        (
            "rm-list target/example-0123456789abcdef.so",
            "rm-list [REDACTED]",
        ),
        ("mkdir -p src/bots", "mkdir -p [REDACTED]"),
        ("tool -p 8080 run", "tool -p [REDACTED] run"),
        ("find src -print", "find src -p[REDACTED]"),
        (
            "see https://docs.example.test/guide/start now",
            "see https://docs.example.test/[REDACTED] now",
        ),
        ("log --author name -n 5", "log --author [REDACTED] -n 5"),
        ("author: a name of two\nnext", "author: [REDACTED]\nnext"),
        ("key, value", "key, [REDACTED]"),
        ("user=name", "user=name"),
    ];

    /// Texts with odd edges.
    fn odd_texts() -> Vec<String> {
        let mut texts: Vec<String> = [
            "",
            "\"",
            "'",
            "\"'\"",
            "\\",
            "\\\"",
            "--token",
            "--token ",
            "--token \\",
            "--token=",
            "-p",
            "-p\"",
            "-u",
            "-u :",
            ":",
            "=",
            "@",
            "://",
            "a://",
            ":@",
            "\0",
            "--token \0",
            "[REDACTED",
            "--token [",
            "key:",
            "key: \n",
            "\u{a0}--token\u{a0}\u{e9}\u{a0}",
        ]
        .map(str::to_owned)
        .into();
        for sign in ["\u{e9}", "\u{1d11e}"] {
            for frame in [
                "SK",
                "echo SKS",
                "--tokenS K",
                "--token SKS",
                "-pSKS",
                "-uS:KS",
                "S=KS",
            ] {
                texts.push(frame.replace('S', sign).replace('K', KEY));
            }
            texts.push(format!("https://host.example.test/{sign}{KEY}"));
            texts.push(format!("password={sign}\\"));
        }
        // An address as the value of a user's name: its colon is not that of `name:KEY`.
        texts.extend(
            [
                r#""user_url": "https://example.test/users/x""#,
                r#"--user-agent "bot (+https://example.test/x)""#,
                "-u https://example.test/a",
                "username=http://example.test/",
                "-u https://example.test:8080/a",
                "user=x_https://name:KEY@example.test:8080/a",
                "user=https://example.test/a name:KEY",
                "user: https://example.test/a, name:KEY",
            ]
            .map(|text| text.replace("KEY", KEY)),
        );
        texts
    }

    #[test]
    fn every_measured_form_of_a_key_is_cut() {
        let passed: Vec<String> = forms()
            .into_iter()
            .filter(|(_, text)| redact_chat_text(text).contains(KEY))
            .map(|(form, _)| form)
            .collect();
        assert!(passed.is_empty(), "these forms pass: {passed:?}");
    }

    #[test]
    fn every_further_form_of_a_key_is_cut() {
        let passed: Vec<&str> = further_forms()
            .into_iter()
            .filter(|(_, text, key)| redact_chat_text(text).contains(key))
            .map(|(form, _, _)| form)
            .collect();
        assert!(passed.is_empty(), "these forms pass: {passed:?}");
    }

    #[test]
    fn a_text_without_a_key_has_a_known_answer() {
        let wrong: Vec<(&str, String)> = PLAIN
            .into_iter()
            .map(|(text, wanted)| (text, wanted, redact_chat_text(text)))
            .filter(|(_, wanted, answer)| answer != wanted)
            .map(|(text, _, answer)| (text, answer))
            .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The name stays, the mark stands in the place of the value, and what follows is kept.
    #[test]
    fn a_cut_leaves_the_name_and_what_follows() {
        let cases = [
            (
                "option",
                "tool --token K run",
                "tool --token [REDACTED] run",
            ),
            (
                "option, quotes",
                "tool --token \"a K\" run",
                "tool --token [REDACTED] run",
            ),
            ("variable", "SESSION=K tool", "SESSION=[REDACTED] tool"),
            (
                "-u",
                "curl -u \"name:K\" run",
                "curl -u \"name:[REDACTED]\" run",
            ),
            ("bare", "echo sk-K | tool", "echo [REDACTED] | tool"),
            (
                "escaped quotes",
                r#"tool "{\"auth\":\"K\",\"n\":1}" run"#,
                r#"tool "{\"auth\":[REDACTED],\"n\":1}" run"#,
            ),
        ];
        for (form, text, wanted) in cases {
            assert!(
                redact_chat_text(&text.replace('K', KEY)) == wanted,
                "{form}"
            );
        }
    }

    #[test]
    fn a_second_pass_changes_nothing() {
        let texts = (forms().into_iter().map(|(_, text)| text))
            .chain(further_forms().into_iter().map(|(_, text, _)| text))
            .chain(PLAIN.into_iter().map(|(text, _)| text.to_owned()))
            .chain(odd_texts());
        for (index, text) in texts.enumerate() {
            let once = redact_chat_text(&text);
            assert!(redact_chat_text(&once) == once, "text {index}");
        }
    }

    /// The mark of the first function stays as it is, also inside quotes.
    #[test]
    fn a_mark_that_stands_is_not_cut_again() {
        for text in [
            "tool --token=[REDACTED] run",
            "tool --token [REDACTED] run",
            r#"{"token":"[REDACTED]","n":1}"#,
            "https://host.example.test/[REDACTED]",
            "echo [REDACTED] run",
            r#"tool "{\"token\":[REDACTED],\"n\":1}" run"#,
            r#"tool "{\"a\":{\"token\":[REDACTED]}}" run"#,
        ] {
            assert_eq!(redact_chat_text(text), text);
        }
    }

    #[test]
    fn a_name_in_brackets_announces_its_value() {
        let answer = redact_chat_text(&format!("config[token]={WORD} run"));
        assert!(
            answer == "config[token]=[REDACTED] run",
            "the name in brackets"
        );
    }

    /// What the file's header names as passing does pass; a form that a rule cuts one day leaves
    /// the header too.
    #[test]
    fn the_forms_that_the_header_names_still_pass() {
        for (form, text) in [
            ("a bare word", "echo InventedWord"),
            ("a sentence", "the password is InventedWord"),
            ("an option that says nothing", "tool -a InventedWord"),
            (
                "a value that begins with a dash",
                "tool --token -InventedWord run",
            ),
            ("a key broken up", "echo Inven1.ted2.Wor3.dKey4"),
            (
                "a host that begins like a key in small letters",
                "https://aizainvented-word.example.test/",
            ),
        ] {
            assert!(redact_chat_text(text) == text, "{form}");
        }
    }

    /// A key as a label of a host: the whole address is the mark, in a second pass too.
    #[test]
    fn an_address_with_a_key_in_its_host_is_cut_whole() {
        let wrong: Vec<&str> = [
            (
                "first label",
                "open https://KEY.example.test/a?b=c now",
                "open [REDACTED] now",
            ),
            (
                "inner label",
                "open https://api.KEY.example.test now",
                "open [REDACTED] now",
            ),
            (
                "a port",
                "open https://KEY.example.test:8080/ now",
                "open [REDACTED] now",
            ),
            (
                "a name in front of it",
                "open https://name:word@KEY.example.test/ now",
                "open [REDACTED] now",
            ),
            (
                "a variable",
                "LINK=wss://KEY.example.test/a tool",
                "LINK=[REDACTED] tool",
            ),
            (
                "quotes",
                "open \"https://KEY.example.test/a\" now",
                "open \"[REDACTED]\" now",
            ),
            (
                "a user's name",
                "tool --user-url https://KEY.example.test/a now",
                "tool --user-url [REDACTED] now",
            ),
            (
                "a known beginning",
                "open https://sk-inventedword.example.test/ now",
                "open [REDACTED] now",
            ),
        ]
        .into_iter()
        .filter(|(_, text, wanted)| {
            let once = redact_chat_text(&text.replace("KEY", KEY));
            once != *wanted || redact_chat_text(&once) != once
        })
        .map(|(form, _, _)| form)
        .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// Hosts that hold no key, each with its answer.
    #[test]
    fn a_host_without_a_key_has_a_known_answer() {
        let wrong: Vec<(&str, String)> = [
            ("https://example.test/a", "https://example.test/[REDACTED]"),
            (
                "https://a-long-name-of-a-host-01.example.test/",
                "https://a-long-name-of-a-host-01.example.test/",
            ),
            (
                "https://host-2026-12-29.example.test:8080/",
                "https://host-2026-12-29.example.test:8080/",
            ),
            ("https://192.0.2.10:8080/", "https://192.0.2.10:8080/"),
            ("http://[2001:db8::1]/", "http://[2001:db8::1]/"),
            // The first function writes a host in small letters.
            (
                "https://AIzaInvented-Word.example.test/",
                "https://aizainvented-word.example.test/",
            ),
            // A long id of a content network, of a container, a UUID, a long word, and a name that
            // begins like a key.
            ("https://d111111abcdef8.cdn.example.test/a.png", REDACTED),
            ("https://0123456789ab.example.test/", REDACTED),
            (
                "https://00000000-0000-4000-8000-00000000000a.example.test/",
                REDACTED,
            ),
            (
                "https://averyveryverylongnameofonesinglehost.example.test/",
                REDACTED,
            ),
            ("https://sk-learning-docs.example.test/", REDACTED),
        ]
        .into_iter()
        .map(|(text, wanted)| (text, wanted, redact_chat_text(text)))
        .filter(|(_, wanted, answer)| answer != wanted || redact_chat_text(answer) != *answer)
        .map(|(text, _, answer)| (text, answer))
        .collect();
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    /// The parts of the generated texts. No part holds a key.
    const PARTS: [&str; 30] = [
        "user",
        "--user",
        "-u",
        "-p",
        "--token",
        "key",
        "https://",
        "http:",
        "://",
        ":",
        "=",
        "@",
        "/",
        "a.test",
        "word",
        " ",
        "\n",
        "\"",
        "'",
        "\\",
        "\\\"",
        "[",
        "]",
        "{",
        "}",
        ",",
        "[REDACTED]",
        "\u{e9}",
        "\u{1d11e}",
        "sk-",
    ];

    /// 6,000 chains of eight parts, always the same ones.
    fn chains() -> Vec<String> {
        let mut state: usize = 1;
        (0..6_000)
            .map(|_| {
                (0..8)
                    .map(|_| {
                        state = (state * 1_109 + 12_345) % 1_048_576;
                        PARTS[(state >> 8) % PARTS.len()]
                    })
                    .collect()
            })
            .collect()
    }

    /// Every pair of the parts and every chain of them has an answer.
    #[test]
    fn no_chain_of_parts_makes_the_scan_panic() {
        for first in PARTS {
            for second in PARTS {
                redact_chat_text(&format!("{first}{second}"));
            }
        }
        for text in chains() {
            redact_chat_text(&text);
        }
    }

    /// The same pairs and chains with a host that is cut behind every `://`: no panic, and nothing
    /// of that host is left.
    #[test]
    fn no_chain_of_parts_keeps_a_host_that_is_cut() {
        let pairs = PARTS
            .into_iter()
            .flat_map(|first| PARTS.map(|second| format!("{first}{second}")));
        for (index, text) in pairs.chain(chains()).enumerate() {
            let text = text.replace("://", "://0123456789ab.test");
            assert!(
                !redact_chat_text(&text).contains("0123456789ab"),
                "text {index}"
            );
        }
    }

    /// What stands joined in front of such an address is cut with it where it looks like a key.
    #[test]
    fn a_key_in_front_of_an_address_that_is_cut_shares_its_mark() {
        let text = "open 0123456789ab=https://0123456789ab.example.test/a now";
        assert_eq!(redact_chat_text(text), "open [REDACTED] now");
    }

    /// The chains that a second pass changes once more, none of them with a key that the first
    /// pass left: three have two marks side by side that become one, one loses the member of a
    /// list behind a mark, one the scheme in front of a marked host, one a line break.
    #[test]
    fn a_second_pass_changes_few_of_the_chains() {
        let changed = chains()
            .into_iter()
            .map(|text| redact_chat_text(&text))
            .filter(|once| redact_chat_text(once) != *once)
            .count();
        assert_eq!(changed, 6);
    }

    /// A shell joins what follows a closing quote to the value in front of it.
    #[test]
    fn a_tail_behind_a_quoted_value_is_cut_with_it() {
        let wrong: Vec<&str> = [
            (
                "option, comma",
                "tool --auth=\"first\",WORD run",
                "tool --auth=[REDACTED] run",
            ),
            (
                "option, colon",
                "tool --auth=\"first\":WORD run",
                "tool --auth=[REDACTED] run",
            ),
            (
                "option, bracket",
                "tool --auth=\"first\"}WORD run",
                "tool --auth=[REDACTED] run",
            ),
            (
                "option and a blank, comma",
                "tool --auth \"first\",WORD run",
                "tool --auth [REDACTED] run",
            ),
            (
                "variable, colon",
                "MYSQL_PWD='first':WORD tool",
                "MYSQL_PWD=[REDACTED] tool",
            ),
            (
                "quoted name, colon",
                "say \"auth\":\"first\":WORD run",
                "say \"auth\":[REDACTED] run",
            ),
            (
                "-u, a quoted name",
                "curl -u \"name\":WORD run",
                "curl -u \"name\":[REDACTED] run",
            ),
        ]
        .into_iter()
        .filter(|(_, text, wanted)| redact_chat_text(&text.replace("WORD", WORD)) != *wanted)
        .map(|(form, _, _)| form)
        .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    /// The next member of a list or of an object is no tail.
    #[test]
    fn the_next_member_behind_a_quoted_value_stays() {
        let wrong: Vec<&str> = [
            (
                "object",
                "say \"auth\":\"first\",\"n\":1 run",
                "say \"auth\":[REDACTED],\"n\":1 run",
            ),
            (
                "object, a blank",
                "say \"auth\": \"first\", \"n\": 1 run",
                "say \"auth\": [REDACTED], \"n\": 1 run",
            ),
            (
                "list of objects",
                "say {\"auth\":\"first\"},{\"n\":1} run",
                "say {\"auth\":[REDACTED]},{\"n\":1} run",
            ),
            (
                "argument list",
                "say \"--auth\",\"first\",\"next\" run",
                "say \"--auth\",[REDACTED],\"next\" run",
            ),
            (
                "bare names",
                "say {auth: \"first\", n: 1} run",
                "say {auth: [REDACTED], n: 1} run",
            ),
            (
                "bare name, a bracket",
                "say {auth:\"first\"} run",
                "say {auth:[REDACTED]} run",
            ),
        ]
        .into_iter()
        .filter(|(_, text, wanted)| redact_chat_text(text) != *wanted)
        .map(|(form, _, _)| form)
        .collect();
        assert!(wrong.is_empty(), "{wrong:?}");
    }

    #[test]
    fn an_odd_text_has_an_answer() {
        for (index, text) in odd_texts().into_iter().enumerate() {
            assert!(!redact_chat_text(&text).contains(KEY), "text {index}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn redact(text: &str, diagnostic: bool) -> String {
        redact_feedback_text(
            text,
            RedactFeedbackTextOptions {
                diagnostic: Some(diagnostic),
            },
        )
    }

    // From test/feedbackPrivacy.test.ts.
    #[test]
    fn hides_path_credentials_in_text_and_nested_json() {
        let urls = [
            (
                "https://hooks.slack.com/services/T000/B000/slack-canary",
                "hooks.slack.com",
            ),
            (
                "https://example.webhook.office.com/webhookb2/teams-canary/IncomingWebhook/key",
                "example.webhook.office.com",
            ),
            (
                "https://example.com/password-reset/reset-canary",
                "example.com",
            ),
            ("https://example.com/invite/invite-canary", "example.com"),
            (
                "https://example.com/callback/callback-canary",
                "example.com",
            ),
            (
                "https://example.com/download/download-canary",
                "example.com",
            ),
            ("https://example.com/%72eset/encoded-canary", "example.com"),
            (
                "https://files.example.com/object-canary?X-Amz-Signature=signature-canary",
                "files.example.com",
            ),
            (
                "https://files.example.com/object-canary?sig=signature-canary",
                "files.example.com",
            ),
        ];
        for diagnostic in [false, true] {
            for (url, host) in urls {
                let sources = [
                    format!("\u{8bf7}\u{6c42}\u{5931}\u{8d25} {url}"),
                    zc_json::stringify::to_string(&serde_json::json!({"detail": {"url": url}})),
                ];
                for source in sources {
                    let output = redact(&source, diagnostic);
                    assert!(
                        !output.contains("canary"),
                        "{diagnostic} {source} -> {output}"
                    );
                    assert!(output.contains(host), "{output}");
                    assert_eq!(redact(&output, diagnostic), output);
                }
            }
        }
    }

    #[test]
    fn diagnostics_hide_unknown_paths_and_user_text_keeps_links() {
        let url = "https://example.com:8443/project/opaque-canary?view=details#section";
        assert_eq!(redact(url, true), "https://example.com:8443/[REDACTED]");
        assert_eq!(
            redact_feedback_text(url, RedactFeedbackTextOptions::default()),
            "https://example.com:8443/project/opaque-canary"
        );
        assert_eq!(
            redact("https://example.com/", false),
            "https://example.com/"
        );
        assert!(!redact("https://example.com/%invalid/opaque-canary", false).contains("canary"));
    }

    #[test]
    fn scrubs_nested_json_and_embedded_strings() {
        let source = zc_json::stringify::to_string(&serde_json::json!({
            "event": "failure",
            "config": {"apiKey": "nested-canary"},
            "note": "API_KEY=embedded-canary",
            "request": {"messages": [{"content": "private-prompt"}]},
            "toolOutput": "private-file",
            "status": 401
        }));
        let output = redact(&source, true);
        for secret in [
            "nested-canary",
            "embedded-canary",
            "private-prompt",
            "private-file",
        ] {
            assert!(!output.contains(secret), "{output}");
        }
        assert!(output.contains("failure"));
        assert!(output.contains("401"));
    }

    #[test]
    fn covers_log_prefixes_urls_private_keys_and_user_paths() {
        let source = concat!(
            r#"[ERROR] {"outer":{"token":"json-canary"},"note":"Authorization: Bearer bearer-canary"}"#,
            "\n",
            "url=https://user:password-canary@example.com/path?api_key=query-canary\n",
            "-----BEGIN PRIVATE KEY-----\npem-canary\n-----END PRIVATE KEY-----\n",
            "/Users/alice/private/work.ts C:\\Users\\bob\\private\\file.txt"
        );
        let output = redact(source, true);
        for secret in [
            "json-canary",
            "bearer-canary",
            "password-canary",
            "query-canary",
            "pem-canary",
            "alice",
            "bob",
        ] {
            assert!(!output.contains(secret), "{secret}: {output}");
        }
    }

    #[test]
    fn plain_text_stays_and_basic_auth_is_cleaned() {
        assert_eq!(redact("1.0", false), "1.0");
        assert!(!redact("Authorization: Basic basic-canary", false).contains("basic-canary"));
        let text =
            "\u{6211}\u{7684} content \u{5b57}\u{6bb5}\u{574f}\u{4e86}\u{ff0c}API_KEY=user-canary";
        let output = redact(text, false);
        assert!(output.contains("\u{6211}\u{7684} content \u{5b57}\u{6bb5}\u{574f}\u{4e86}"));
        assert!(!output.contains("user-canary"));
    }

    #[test]
    fn cleans_embedded_strings_and_every_fragment_of_a_line() {
        let source = [
            zc_json::stringify::to_string(&serde_json::json!({
                "error": "failed config: {\"apiKey\":\"nested-canary\"}",
                "status": 500
            })),
            r#"[info] {"apiKey":"prefix-canary"} {"status":401}"#.to_owned(),
            r#"[info] {"cookie":"cookie-canary"} trailing text"#.to_owned(),
        ]
        .join("\n");
        for diagnostic in [false, true] {
            let output = redact(&source, diagnostic);
            assert!(!output.contains("canary"), "{output}");
            assert!(output.contains("500"));
            assert!(output.contains("401"));
            assert!(output.contains("trailing text"));
        }
    }

    #[test]
    fn multi_line_and_truncated_structures_stay_redacted() {
        let keys = [
            "cookie",
            "passwd",
            "passphrase",
            "privateKey",
            "access_key",
            "api\\u004bey",
        ];
        for key in keys {
            let sources = [
                format!("[info] config {{\n  \"{key}\": \"pretty-canary\"\n}}"),
                format!("{{\"{key}\":\"truncated-canary"),
                format!("\"{key}\":\"bare-canary"),
                format!("[info] {{\"{key}\": {{\n \"value\": \"nested-canary\"\n"),
            ];
            for source in sources {
                assert!(!redact(&source, false).contains("canary"), "{source}");
            }
        }
    }

    #[test]
    fn bodies_are_cleaned_only_in_diagnostic_mode() {
        let keys = [
            "input", "output", "args", "env", "headers", "stdout", "data", "params",
        ];
        for key in keys {
            let sources = [
                format!("[info] details {{\n \"{key}\": {{\"value\":\"body-canary\"}}\n}}"),
                format!("[info] details {{\n \"{key}\": {{\n \"value\":\"body-canary\""),
                format!("{key}: body-canary with spaces"),
            ];
            for source in sources {
                assert!(!redact(&source, true).contains("body-canary"), "{source}");
                assert!(redact(&source, false).contains("body-canary"), "{source}");
            }
        }
    }

    #[test]
    fn brackets_and_escaped_quotes_keep_fragment_bounds() {
        let source = r#"[info] {"note":"a } and \" quote","status":200} [done]"#;
        assert_eq!(redact(source, true), source);
    }

    #[test]
    fn brackets_and_markers_do_not_hide_other_fields() {
        for source in [
            r#"password="first{canary}last""#,
            "Bearer first[canary]last",
            "token=known passphrase=other-canary",
            "passphrase=[REDACTED]canary",
        ] {
            assert!(!redact(source, false).contains("canary"), "{source}");
        }
        assert!(!redact("input: first [canary] last-canary", true).contains("canary"));
    }
}
