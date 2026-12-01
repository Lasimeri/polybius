//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-content.ts`: the readable text
//! of a response (HTML turned into markdown by the original's regular expressions, other text
//! trimmed, binary types refused) and the cut of a page for the processing model.
//!
//! The expressions run through `zc_regex::JsRegex`, so they match as JavaScript does.
//! `maybePersistRawContent` is not ported: the tool context has no artifact store port yet, so a
//! large page is never stored and `artifactUri` / `artifactPath` stay absent.

use std::sync::LazyLock;

use serde_json::Value;
use zc_regex::JsRegex;

use crate::tool::handlers::webfetch_constants::MAX_MODEL_INPUT_CHARS;
use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::types::ToolError;

/// The text of a response body of `content_type`: markdown for HTML, trimmed text otherwise.
pub fn extract_readable_content(body: &[u8], content_type: &str) -> Result<String, ToolError> {
    let mime = content_type
        .split(';')
        .next()
        .unwrap_or("")
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase();
    if !is_text_like_mime(&mime) {
        let shown = if mime.is_empty() {
            "unknown"
        } else {
            mime.as_str()
        };
        return Err(web_fetch_error(
            WebFetchErrorCode::FetchFailed,
            &format!("Unsupported WebFetch content type: {shown}"),
            fields(&[("contentType", Value::from(content_type))]),
            None,
        ));
    }
    // `TextDecoder().decode`: UTF-8 with replacement characters, a leading BOM dropped.
    let text = String::from_utf8_lossy(body);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    if mime == "text/html" || mime == "application/xhtml+xml" || content_type.contains("html") {
        return Ok(html_to_markdown(text));
    }
    Ok(text
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_string())
}

/// `content` cut for the processing model: at most [`MAX_MODEL_INPUT_CHARS`] UTF-16 units, with
/// a note when it was cut.
pub fn truncate_content_for_model(content: &str) -> (String, bool) {
    let units: Vec<u16> = content.encode_utf16().collect();
    if units.len() <= MAX_MODEL_INPUT_CHARS {
        return (content.to_string(), false);
    }
    let suffix = "\n\n[WebFetch content truncated before prompt processing]";
    let max_body_chars = MAX_MODEL_INPUT_CHARS.saturating_sub(suffix.encode_utf16().count());
    let body = String::from_utf16_lossy(&units[..max_body_chars]);
    (format!("{body}{suffix}"), true)
}

fn regex(pattern: &str, flags: &str) -> JsRegex {
    JsRegex::new(pattern, flags).expect("the WebFetch expressions are valid")
}

/// The replacements of `htmlToMarkdown`, in order.
static HTML_RULES: LazyLock<Vec<(JsRegex, &'static str)>> = LazyLock::new(|| {
    vec![
        (regex(r"<!--[\s\S]*?-->", "g"), ""),
        (regex(r"<script\b[\s\S]*?<\/script>", "gi"), ""),
        (regex(r"<style\b[\s\S]*?<\/style>", "gi"), ""),
        (regex(r"<noscript\b[\s\S]*?<\/noscript>", "gi"), ""),
        (regex(r"<h1\b[^>]*>([\s\S]*?)<\/h1>", "gi"), "\n# $1\n"),
        (regex(r"<h2\b[^>]*>([\s\S]*?)<\/h2>", "gi"), "\n## $1\n"),
        (regex(r"<h3\b[^>]*>([\s\S]*?)<\/h3>", "gi"), "\n### $1\n"),
        (regex(r"<h4\b[^>]*>([\s\S]*?)<\/h4>", "gi"), "\n#### $1\n"),
        (regex(r"<h5\b[^>]*>([\s\S]*?)<\/h5>", "gi"), "\n##### $1\n"),
        (regex(r"<h6\b[^>]*>([\s\S]*?)<\/h6>", "gi"), "\n###### $1\n"),
        (
            regex(
                r#"<a\b[^>]*href=["']([^"']+)["'][^>]*>([\s\S]*?)<\/a>"#,
                "gi",
            ),
            "[$2]($1)",
        ),
        (regex(r"<li\b[^>]*>([\s\S]*?)<\/li>", "gi"), "\n- $1"),
        (regex(r"<br\s*\/?>", "gi"), "\n"),
        (
            regex(
                r"<\/(?:p|div|section|article|header|footer|tr|table|ul|ol)>",
                "gi",
            ),
            "\n",
        ),
        (regex(r"<[^>]+>", "g"), ""),
    ]
});

static SPACES: LazyLock<JsRegex> = LazyLock::new(|| regex(r"[ \t]+", "g"));
static HEX_ENTITY: LazyLock<JsRegex> = LazyLock::new(|| regex(r"&#x([0-9a-f]+);", "gi"));
static DECIMAL_ENTITY: LazyLock<JsRegex> = LazyLock::new(|| regex(r"&#(\d+);", "g"));

fn html_to_markdown(html: &str) -> String {
    let mut content = html.to_string();
    for (pattern, replacement) in HTML_RULES.iter() {
        content = pattern.replace(&content, replacement);
    }
    let decoded = decode_html_entities(&content);
    let lines: Vec<String> = decoded
        .split('\n')
        .map(|line| {
            SPACES
                .replace(line, " ")
                .trim_matches(zc_json::number::is_js_whitespace)
                .to_string()
        })
        .collect();
    // Blank lines are kept only after a non-blank line (runs collapse to one).
    let kept: Vec<&str> = lines
        .iter()
        .enumerate()
        .filter(|(index, line)| {
            !line.is_empty()
                || index
                    .checked_sub(1)
                    .and_then(|i| lines.get(i))
                    .is_none_or(|previous| !previous.is_empty())
        })
        .map(|(_, line)| line.as_str())
        .collect();
    kept.join("\n")
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_string()
}

fn decode_html_entities(value: &str) -> String {
    let simple = value
        .replace("&nbsp;", " ")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let hex = HEX_ENTITY.replace_with(&simple, |captures| {
        code_point(captures.get(1).map_or("", |m| m.as_str()), 16)
            .unwrap_or_else(|| captures.whole().as_str().to_string())
    });
    DECIMAL_ENTITY.replace_with(&hex, |captures| {
        code_point(captures.get(1).map_or("", |m| m.as_str()), 10)
            .unwrap_or_else(|| captures.whole().as_str().to_string())
    })
}

/// `String.fromCodePoint(Number.parseInt(digits, radix))` (an invalid code point would throw a
/// `RangeError` in JavaScript; the entity is then left as it is).
fn code_point(digits: &str, radix: u32) -> Option<String> {
    let value = u32::from_str_radix(digits, radix).ok()?;
    char::from_u32(value).map(String::from)
}

fn is_text_like_mime(mime: &str) -> bool {
    mime.is_empty()
        || mime.starts_with("text/")
        || mime == "application/json"
        || mime == "application/xml"
        || mime == "application/xhtml+xml"
        || mime == "application/javascript"
        || mime == "application/x-javascript"
        || mime.ends_with("+json")
        || mime.ends_with("+xml")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The extractions the original printed (lanes/t3/webfetch_probe.ts, `content` lines).
    #[test]
    fn content_is_extracted_as_the_original() {
        let html = "<!doctype html><html><head><title>T</title><style>p{}</style><script>var x = \"<p>\";</script></head><body>\n<!-- note -->\n<h1>Main  Title</h1>\n<p>First &amp; second &lt;tag&gt; &quot;q&quot; &#39;s&#39; &#x41;&#66;&nbsp;end.</p>\n<div>  spaced   out\ttext </div>\n<ul><li>one</li><li><a href=\"https://example.com/x\">link</a></li></ul>\n\n\n<h3 class=\"c\">Sub</h3><br/>line<br>two\n<noscript>no</noscript><table><tr><td>a</td><td>b</td></tr></table>\n</body></html>";
        assert_eq!(
            extract_readable_content(html.as_bytes(), "text/html; charset=utf-8").unwrap(),
            "T\n\n# Main Title\n\nFirst & second <tag> \"q\" 's' AB end.\n\nspaced out text\n\n- one\n- [link](https://example.com/x)\n\n### Sub\n\nline\ntwo\nab"
        );
        assert_eq!(
            extract_readable_content(b"  plain text \n", "text/plain").unwrap(),
            "plain text"
        );
        assert_eq!(
            extract_readable_content(br#"{"a":1}"#, "application/json").unwrap(),
            r#"{"a":1}"#
        );
        assert_eq!(extract_readable_content(b"x", "").unwrap(), "x");
        assert_eq!(
            extract_readable_content(b"<p>x</p>", "application/xhtml+xml").unwrap(),
            "x"
        );
        assert_eq!(
            extract_readable_content(b"x", "image/png")
                .unwrap_err()
                .message,
            "Unsupported WebFetch content type: image/png"
        );
        assert_eq!(
            extract_readable_content(b"<b>x</b>y", "application/vnd.something+html")
                .unwrap_err()
                .message,
            "Unsupported WebFetch content type: application/vnd.something+html"
        );
        assert_eq!(
            truncate_content_for_model("abc"),
            ("abc".to_string(), false)
        );
        let (long, truncated) = truncate_content_for_model(&"x".repeat(100_005));
        assert!(truncated);
        assert_eq!(long.encode_utf16().count(), 100_000);
        assert!(long.ends_with("xxxxx\n\n[WebFetch content truncated before prompt processing]"));
    }
}
