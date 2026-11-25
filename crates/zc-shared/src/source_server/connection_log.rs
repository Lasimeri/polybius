//! Port of `packages/shared/src/source-server/connectionLog.ts`: the redaction boundary of every
//! user-visible remote connection log.
//!
//! Differences from the TypeScript (the `regex` engine has no lookaround):
//! - The secret token pattern `(?<!\w)secret(?!\w)` is a hand-written scan with the same rule
//!   ([`replace_secret_tokens`]): a literal, non-overlapping, leftmost search where an ASCII word
//!   character at either edge of the secret must not touch another ASCII word character.
//! - The quoted header key rule ends its first alternative with the lookahead
//!   `\[redacted\](?=[,}\]\r\n]|$)`. Here the rule captures the rest of the line and the
//!   replacement closure decides: a value that starts with `[redacted]` followed by one of those
//!   characters (or the end of the line) keeps the text after it, which is then redacted by the
//!   same rule again, exactly where the global JavaScript search would continue.

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use zc_json::number::is_js_whitespace;
use zc_regex::{Captures, JsRegex};

struct Patterns {
    unquoted_path_suffix: JsRegex,
    pem_block: JsRegex,
    quoted_header: JsRegex,
    header: JsRegex,
    auth_scheme: JsRegex,
    credential_field: JsRegex,
    uuid: JsRegex,
    url: JsRegex,
    double_quoted_path: JsRegex,
    single_quoted_path: JsRegex,
    windows_path: JsRegex,
    posix_path: JsRegex,
    ansi_escape: JsRegex,
}

fn compile(pattern: &str, flags: &str) -> JsRegex {
    JsRegex::new(pattern, flags).expect("the connection log patterns are valid expressions")
}

fn patterns() -> &'static Patterns {
    static PATTERNS: OnceLock<Patterns> = OnceLock::new();
    PATTERNS.get_or_init(|| Patterns {
        unquoted_path_suffix: compile(
            r"(?:: connect: (?:no such file or directory|connection refused|permission denied)|(?:\s+(?:failed with exit code -?\d+|permission denied|no space left on device|read-only file system|[\w-]+=\[redacted\]))+)\.?$",
            "iu",
        ),
        pem_block: compile(r"-----BEGIN [\s\S]*?-----END [^-]+-----", "g"),
        quoted_header: compile(
            r#"(["'](?:authorization|(?:set-)?cookie)["'][ \t]*[:=][ \t]*)(?:("(?:\\.|[^"\\\r\n])*"|'(?:\\.|[^'\\\r\n])*')|([^\r\n]*))"#,
            "gi",
        ),
        header: compile(
            r"(\b(?:authorization|(?:set-)?cookie)[ \t]*[:=][ \t]*)[^\r\n]*",
            "gi",
        ),
        auth_scheme: compile(r#"\b(Bearer|Basic)[ \t]+[^\s,"'};]+"#, "gi"),
        credential_field: compile(
            r#"(["']?(?:[\w-]*token|[\w-]*api[_-]?key|[\w-]*secret|password|passphrase|privateKey|credentialRef|credentialId|profileId|sourceServerId|serverId|deviceId)["']?\s*[:=]\s*)(?:"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s,;}]+)"#,
            "gi",
        ),
        uuid: compile(
            r"\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b",
            "gi",
        ),
        url: compile(r#"(?:https?|wss?|file|unix|npipe|tcp):\/\/[^\s"'<>]+"#, "gi"),
        double_quoted_path: compile(
            r#""(?:~?\/|[A-Za-z]:[\\/]|\\\\)(?:\\[^\r\n]|[^"\\\r\n])*""#,
            "g",
        ),
        single_quoted_path: compile(r#"'(?:~?\/|[A-Za-z]:[\\/]|\\\\)[^'\r\n]*'"#, "g"),
        windows_path: compile(r#"(?:[A-Za-z]:[\\/]|\\\\)[^\r\n"'<>]+"#, "g"),
        posix_path: compile(r#"(^|[\s("'=:\[])(~?\/[^\r\n"'<>),;]+)"#, "g"),
        ansi_escape: compile(r"\u001b\[[0-9;]*[A-Za-z]", "g"),
    })
}

fn redact_unquoted_path(value: &str) -> String {
    // A bare path may contain spaces, so a user name or directory after a space must not pass as
    // body text. Only the machine-recognisable diagnostic tail and fields that are already
    // redacted are kept; any other tail that cannot be told apart stays filtered, and producers
    // should quote their paths.
    // Root cause: Docker errors print a bare socket path after the URL, and the old rule
    // swallowed the trailing connect system error with it; only these three diagnostics with a
    // clear separator pass, and path boundaries are still never guessed from spaces.
    let suffix = patterns()
        .unquoted_path_suffix
        .find(value)
        .map(|found| found.as_str())
        .unwrap_or_default();
    format!("[redacted-path]{suffix}")
}

fn is_ascii_word(char: char) -> bool {
    char.is_ascii_alphanumeric() || char == '_'
}

/// Root cause: known secrets used to be replaced as substrings, so a short password (such as
/// `dev`) turned the fixed text `device` into `[redacted]ice`, and the log revealed the password.
/// A secret must match as a whole token: when its first or last character is an ASCII word
/// character, the neighbouring character must not be one too; Chinese and other non-ASCII
/// characters still count as boundaries.
fn replace_secret_tokens(text: &str, secret: &str) -> String {
    let check_before = secret.chars().next().is_some_and(is_ascii_word);
    let check_after = secret.chars().next_back().is_some_and(is_ascii_word);
    let mut out = String::with_capacity(text.len());
    let mut position = 0;
    while position < text.len() {
        let rest = &text[position..];
        let before_ok = !check_before
            || !text[..position]
                .chars()
                .next_back()
                .is_some_and(is_ascii_word);
        if before_ok && rest.starts_with(secret) {
            let after_ok = !check_after
                || !rest[secret.len()..]
                    .chars()
                    .next()
                    .is_some_and(is_ascii_word);
            if after_ok {
                out.push_str("[redacted]");
                position += secret.len();
                continue;
            }
        }
        let char = rest
            .chars()
            .next()
            .expect("position is a char boundary inside the text");
        out.push(char);
        position += char.len_utf8();
    }
    out
}

fn redact_quoted_headers(text: &str) -> String {
    patterns()
        .quoted_header
        .replace_all_with(text, |captures: &Captures<'_>| {
            let prefix = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            if captures.get(2).is_some() {
                return format!("{prefix}[redacted]");
            }
            let rest = captures.get(3).map(|m| m.as_str()).unwrap_or_default();
            if let Some(after) = rest.strip_prefix("[redacted]") {
                let boundary = match after.chars().next() {
                    None => true,
                    Some(next) => matches!(next, ',' | '}' | ']'),
                };
                if boundary {
                    return format!("{prefix}[redacted]{}", redact_quoted_headers(after));
                }
            }
            format!("{prefix}[redacted]")
        })
}

/// The filtering boundary shared by every user-visible connection log (feedback attachments
/// included); the raw diagnostics are written to disk separately.
pub fn sanitize_remote_connection_log(message: &str, secrets: &[&str]) -> String {
    let patterns = patterns();
    let mut ordered: Vec<&str> = secrets
        .iter()
        .copied()
        .filter(|secret| !secret.is_empty())
        .collect();
    ordered.sort_by_key(|secret| std::cmp::Reverse(zc_json::utf16::len(secret)));
    let mut result = message.to_owned();
    for secret in ordered {
        result = replace_secret_tokens(&result, secret);
    }
    let result = patterns.pem_block.replace(&result, "[redacted]");
    // Basic and Cookie header values may contain spaces and semicolons, so cutting at one token
    // would leak the remaining credentials. Only quoted keys are treated as structured fields;
    // an ordinary header is masked to the end of the line, including whatever follows a quoted
    // value.
    let result = redact_quoted_headers(&result);
    let result = patterns.header.replace(&result, "$1[redacted]");
    let result = patterns.auth_scheme.replace(&result, "$1 [redacted]");
    let result = patterns.credential_field.replace(&result, "$1[redacted]");
    let result = patterns.uuid.replace(&result, "[redacted]");
    // Root cause: docker CLI errors carry the daemon address (unix://, npipe://, tcp://). The old
    // rule did not know these schemes, and the `x:/` inside `unix:` was taken by the Windows
    // drive rule below as the start of a path and masked to the end of the line, hiding causes
    // such as "Is the docker daemon running?". They are masked as whole URLs, keeping the text
    // after them.
    let result = patterns.url.replace(&result, "[redacted-url]");
    // Quotes give an exact boundary and keep the text after them; without quotes the end of a
    // path cannot be guessed from spaces.
    let result = patterns
        .double_quoted_path
        .replace(&result, "[redacted-path]");
    let result = patterns
        .single_quoted_path
        .replace(&result, "[redacted-path]");
    let result = patterns
        .windows_path
        .replace_with(&result, |captures: &Captures<'_>| {
            redact_unquoted_path(captures.whole().as_str())
        });
    let result = patterns
        .posix_path
        .replace_with(&result, |captures: &Captures<'_>| {
            let prefix = captures.get(1).map(|m| m.as_str()).unwrap_or_default();
            let path = captures.get(2).map(|m| m.as_str()).unwrap_or_default();
            format!("{prefix}{}", redact_unquoted_path(path))
        });
    // Strip terminal ANSI control sequences; the user log keeps readable text only.
    let result = patterns.ansi_escape.replace(&result, "");
    result.trim_matches(is_js_whitespace).to_owned()
}

/// The log level of a remote connection failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RemoteConnectionLogLevel {
    /// `"info"`
    Info,
    /// `"error"`
    Error,
}

/// `info` for the failures the user caused or must act on (install required, canceled),
/// `error` for everything else.
pub fn remote_connection_failure_log_level(code: &str) -> RemoteConnectionLogLevel {
    if code == "source-server-install-required"
        || code == "remote-connection-canceled"
        || code == "remote-bind-canceled"
    {
        RemoteConnectionLogLevel::Info
    } else {
        RemoteConnectionLogLevel::Error
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sanitize(message: &str) -> String {
        sanitize_remote_connection_log(message, &[])
    }

    // From test/sourceServerConnectionLog.test.ts.
    #[test]
    fn credentials_leave_no_secret_and_filtering_is_idempotent() {
        let cases = [
            ("apiKey: test-key", "apiKey: [redacted]"),
            (
                r#"{"api_key":"test-key","status":"failed"}"#,
                r#"{"api_key":[redacted],"status":"failed"}"#,
            ),
            ("client_secret=test-secret", "client_secret=[redacted]"),
            ("x-api-key: test-key", "x-api-key: [redacted]"),
            (
                "providerApiKey=test-key provider-secret=test-secret",
                "providerApiKey=[redacted] provider-secret=[redacted]",
            ),
            (
                "Authorization: Basic dXNlcjpwYXNz",
                "Authorization: [redacted]",
            ),
            (
                "Authorization: Bearer test-token",
                "Authorization: [redacted]",
            ),
            ("Cookie: session=first; other=second", "Cookie: [redacted]"),
            (
                r#"Cookie: "session=first"; other=second"#,
                "Cookie: [redacted]",
            ),
            (
                r#"Authorization: "Basic first" trailing-secret"#,
                "Authorization: [redacted]",
            ),
            (
                "Set-Cookie: session=first; Path=/; HttpOnly",
                "Set-Cookie: [redacted]",
            ),
            (
                r#"{"authorization":"Basic dXNlcjpwYXNz","cookie":"a=first; b=second"}"#,
                r#"{"authorization":[redacted],"cookie":[redacted]}"#,
            ),
            (
                r#"{"api_key":"prefix\"suffix","status":"failed"}"#,
                r#"{"api_key":[redacted],"status":"failed"}"#,
            ),
            ("Basic dXNlcjpwYXNz", "Basic [redacted]"),
            ("Bearer test-token", "Bearer [redacted]"),
            (
                "Authorization: Basic test-secret\r\nCookie: a=first; b=second\r\nprobe failed",
                "Authorization: [redacted]\r\nCookie: [redacted]\r\nprobe failed",
            ),
        ];
        for (raw, expected) in cases {
            let result = sanitize(raw);
            assert_eq!(result, expected, "{raw}");
            assert_eq!(sanitize(&result), result, "{raw}");
        }
    }

    #[test]
    fn masks_paths_and_keeps_the_failure_reason() {
        let cases = [
            "/home/dev/.zcode/server",
            "~/server",
            "C:\\Users\\dev\\server",
            "\\\\host\\share\\server",
        ];
        for path in cases {
            assert_eq!(
                sanitize(&format!(
                    "Installing ZCode Server to {path} failed with exit code 1"
                )),
                "Installing ZCode Server to [redacted-path] failed with exit code 1",
                "{path}"
            );
        }
    }

    #[test]
    fn masks_quoted_paths_with_spaces_whole() {
        let cases = [
            r#""/home/dev/My Server""#,
            "'/home/dev/My Server'",
            r#""C:\Users\Some Name\server""#,
            r"'\\host\Shared Folder\server'",
        ];
        for path in cases {
            assert_eq!(
                sanitize(&format!("Installing to {path} failed with exit code 1")),
                "Installing to [redacted-path] failed with exit code 1",
                "{path}"
            );
        }
    }

    #[test]
    fn known_secrets_match_whole_tokens() {
        let raw = "File /tmp/server failed with exit code 1 password=prefixdevsuffix";
        let result = sanitize_remote_connection_log(raw, &["dev"]);
        assert_eq!(
            result,
            "File [redacted-path] failed with exit code 1 password=[redacted]"
        );
        assert_eq!(sanitize(&result), result);
        assert_eq!(
            sanitize_remote_connection_log("auth dev failed: 'dev', (dev)", &["dev"]),
            "auth [redacted] failed: '[redacted]', ([redacted])"
        );
    }

    #[test]
    fn short_secrets_inside_words_are_kept_but_next_to_chinese_are_masked() {
        assert_eq!(
            sanitize_remote_connection_log("Checking the remote device", &["dev"]),
            "Checking the remote device"
        );
        assert_eq!(
            sanitize_remote_connection_log("使用密码dev登录失败", &["dev"]),
            "使用密码[redacted]登录失败"
        );
    }

    #[test]
    fn secrets_with_punctuation_edges_match_next_to_word_characters() {
        assert_eq!(
            sanitize_remote_connection_log("login x!p@ss! end", &["!p@ss!"]),
            "login x[redacted] end"
        );
    }

    #[test]
    fn unquoted_paths_with_spaces_stay_conservative() {
        assert_eq!(
            sanitize("Installing /home/dev/My Private Server failed with exit code 1"),
            "Installing [redacted-path] failed with exit code 1"
        );
        assert_eq!(
            sanitize("File C:\\Users\\Private Name\\Project Files"),
            "File [redacted-path]"
        );
    }

    #[test]
    fn windows_and_unc_punctuation_is_not_a_boundary() {
        let cases = [
            "C:\\Users\\Doe, Jane\\secret",
            "C:\\Users\\Secret (Private)\\token",
            "\\\\host\\private;folder\\secret",
        ];
        for path in cases {
            assert_eq!(
                sanitize(&format!("File {path} failed with exit code 1")),
                "File [redacted-path] failed with exit code 1",
                "{path}"
            );
        }
    }

    #[test]
    fn json_escaped_paths_do_not_end_the_boundary_early() {
        let path = zc_json::stringify::quote("/home/dev/private \"quoted\" directory");
        assert_eq!(
            sanitize(&format!("File {path} failed with exit code 1")),
            "File [redacted-path] failed with exit code 1"
        );
    }

    #[test]
    fn redacted_header_values_keep_the_following_fields() {
        assert_eq!(
            sanitize(r#"{"cookie":[redacted],"authorization":"x"}"#),
            r#"{"cookie":[redacted],"authorization":[redacted]}"#
        );
        assert_eq!(
            sanitize(r#""cookie": [redacted] tail"#),
            r#""cookie": [redacted]"#
        );
        assert_eq!(
            sanitize("connect unix:///var/run/docker.sock: Is the docker daemon running?\u{1b}[0m"),
            "connect [redacted-url] Is the docker daemon running?"
        );
    }

    #[test]
    fn log_levels() {
        assert_eq!(
            remote_connection_failure_log_level("remote-bind-canceled"),
            RemoteConnectionLogLevel::Info
        );
        assert_eq!(
            remote_connection_failure_log_level("other"),
            RemoteConnectionLogLevel::Error
        );
    }
}
