//! Port of `apps/zcode-cli/packages/adapters/src/http/response-body.ts`: reads a response body
//! whole, refusing a declared or an actual size above the limit and stopping on cancellation.
//!
//! The body is a `zc_net` streaming body (`None` for a status without a body, such as 204 or
//! 304); `Headers.get("content-length")` is the joined header value.

use zc_contracts::interfaces::http_client_port::{
    HttpClientErrorCode, HttpClientErrorDetails, HttpClientPortError, create_http_client_error,
};
use zc_net::body::Body;
use zc_net::headers::Headers;
use zc_rt::CancelToken;

/// What [`read_response_body`] reads from.
pub struct ResponseLike<'a> {
    /// The status.
    pub status: u16,
    /// The headers.
    pub headers: &'a Headers,
    /// The body, `None` for a status without one.
    pub body: Option<&'a mut Body>,
}

/// The whole body, at most `max_response_bytes` bytes.
pub fn read_response_body(
    response: ResponseLike<'_>,
    max_response_bytes: i64,
    cancel: &CancelToken,
    url: &str,
) -> Result<Vec<u8>, HttpClientPortError> {
    let error = |code, message: String| {
        create_http_client_error(HttpClientErrorDetails {
            code,
            url: Some(url.to_string()),
            status: Some(i64::from(response.status)),
            message,
            cause: None,
        })
    };
    if max_response_bytes < 0 {
        return Err(error(
            HttpClientErrorCode::TooLarge,
            "HTTP response size limit must not be negative".to_string(),
        ));
    }
    if let Some(declared) = response
        .headers
        .get_combined("content-length")
        .and_then(|value| parse_int_prefix(&value))
        && declared > max_response_bytes
    {
        return Err(error(
            HttpClientErrorCode::TooLarge,
            format!(
                "HTTP response is too large: content-length={declared}, max={max_response_bytes}"
            ),
        ));
    }
    // No body stream only happens for statuses without a body: the body is empty.
    let Some(body) = response.body else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut chunk = vec![0_u8; 64 * 1024];
    loop {
        if cancel.is_cancelled() {
            return Err(error(
                HttpClientErrorCode::Cancelled,
                "HTTP request was cancelled while reading response body".to_string(),
            ));
        }
        let read = match body.read(&mut chunk, cancel) {
            Ok(read) => read,
            Err(zc_net::error::NetError::Cancelled(_)) => {
                return Err(error(
                    HttpClientErrorCode::Cancelled,
                    "HTTP request was cancelled while reading response body".to_string(),
                ));
            }
            Err(failure) => {
                return Err(error(
                    HttpClientErrorCode::NetworkError,
                    failure.to_string(),
                ));
            }
        };
        if read == 0 {
            break;
        }
        if (out.len() + read) as i64 > max_response_bytes {
            return Err(error(
                HttpClientErrorCode::TooLarge,
                format!("HTTP response is too large: bytes>{max_response_bytes}"),
            ));
        }
        out.extend_from_slice(&chunk[..read]);
    }
    Ok(out)
}

/// `Number.parseInt(value, 10)` when finite: the leading decimal digits after white space and
/// an optional sign.
fn parse_int_prefix(value: &str) -> Option<i64> {
    let trimmed = value.trim_start_matches(zc_json::number::is_js_whitespace);
    let (sign, digits) = match trimmed.as_bytes().first() {
        Some(b'-') => (-1, &trimmed[1..]),
        Some(b'+') => (1, &trimmed[1..]),
        _ => (1, trimmed),
    };
    let end = digits
        .bytes()
        .position(|byte| !byte.is_ascii_digit())
        .unwrap_or(digits.len());
    let number: i64 = digits[..end].parse().ok()?;
    Some(sign * number)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_length_is_read_as_parse_int_does() {
        assert_eq!(parse_int_prefix("123"), Some(123));
        assert_eq!(parse_int_prefix(" 12abc"), Some(12));
        assert_eq!(parse_int_prefix("abc"), None);
        assert_eq!(parse_int_prefix("-5"), Some(-5));
        let headers = Headers::new();
        assert_eq!(
            read_response_body(
                ResponseLike {
                    status: 204,
                    headers: &headers,
                    body: None,
                },
                10,
                &CancelToken::new(),
                "http://x/"
            )
            .unwrap(),
            Vec::<u8>::new()
        );
        let error = read_response_body(
            ResponseLike {
                status: 200,
                headers: &headers,
                body: None,
            },
            -1,
            &CancelToken::new(),
            "http://x/",
        )
        .unwrap_err();
        assert_eq!(
            error.message,
            "HTTP response size limit must not be negative"
        );
    }
}
