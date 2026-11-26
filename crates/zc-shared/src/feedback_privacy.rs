//! Port of `packages/shared/src/feedbackPrivacy.ts`: redaction of user feedback text.
//!
//! Troubleshooting material for user feedback only; it must never be applied to model requests
//! or authentication payloads.
//!
//! Offsets are byte offsets of the Rust string. Every offset the algorithm stops at is the
//! position of an ASCII character (or the end), so they mark the same places as the UTF-16
//! offsets of the TypeScript.

use std::sync::LazyLock;

use serde_json::{Map, Value};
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
