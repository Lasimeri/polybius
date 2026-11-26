//! Port of `apps/zcode-cli/packages/adapters/src/network/incoming-response.ts`: the single
//! entry by which a response of the adapters' own requests (proxy, custom CA, public DNS check)
//! reaches the layers above (docs/design/v2/model/http-proxy.md "Behaviour").
//!
//! Why (measured 2026-09-29): two adapters built `new Response(stream, { status })` inside the
//! `http.request` callback. A WHATWG `Response` only takes 200-599, and 204 / 205 / 304 may not
//! carry a body; LinkedIn answers crawlers with 999, the constructor threw a RangeError in the
//! callback, nobody could catch it and the agent process died with an uncaughtException. So: the
//! status is read as is, null-body statuses get no stream, and whether a response can become a
//! `Response` is decided by [`to_web_response`] alone, as an ordinary error.
//!
//! Differences from the TypeScript: the message is a `zc_net::client::Response`; Node always
//! having a status there, the 502 fallback for a missing status code does not exist. A
//! "web Response" is the same [`IncomingResponse`] once its status is representable.

use zc_net::body::Body;
use zc_net::client::Response;
use zc_net::headers::Headers;
use zc_rt::CancelToken;

/// The null body statuses of the Fetch standard: no body, and `Response` may not attach one.
const NULL_BODY_STATUSES: [u16; 5] = [101, 103, 204, 205, 304];
/// The status range a `Response` can represent (inclusive).
const MIN_WEB_RESPONSE_STATUS: u16 = 200;
const MAX_WEB_RESPONSE_STATUS: u16 = 599;

/// The error code of [`UnsupportedHttpStatusError`].
pub const UNSUPPORTED_HTTP_STATUS_CODE: &str = "ZCODE_UNSUPPORTED_HTTP_STATUS";

/// A response read as is: the status is not clipped, the body streams (`None` for null-body
/// statuses).
#[derive(Debug)]
pub struct IncomingResponse {
    pub status: u16,
    pub status_text: String,
    pub headers: Headers,
    pub body: Option<Body>,
}

/// A status a `Response` cannot represent. Shaped like the native fetch network failure
/// (`TypeError`); callers branch on the code, not the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsupportedHttpStatusError {
    pub status: u16,
}

impl UnsupportedHttpStatusError {
    /// `"ZCODE_UNSUPPORTED_HTTP_STATUS"`.
    pub const CODE: &'static str = UNSUPPORTED_HTTP_STATUS_CODE;
    /// The JavaScript class it derives from.
    pub const NAME: &'static str = "TypeError";
}

impl std::fmt::Display for UnsupportedHttpStatusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "HTTP response status {} is outside {MIN_WEB_RESPONSE_STATUS}-{MAX_WEB_RESPONSE_STATUS} and cannot be returned as a fetch Response",
            self.status
        )
    }
}

impl std::error::Error for UnsupportedHttpStatusError {}

/// Reads a response as is.
pub fn read_incoming_response(message: Response) -> IncomingResponse {
    let status = message.status;
    let mut headers = Headers::new();
    for (name, value) in message.headers.iter() {
        headers.append(name, value);
    }
    let null_body = NULL_BODY_STATUSES.contains(&status);
    let mut body = message.body;
    // A null-body response is still read to its end so the socket can return to the pool.
    if null_body {
        let mut scratch = [0_u8; 1024];
        let cancel = CancelToken::new();
        while !body.is_finished() {
            match body.read(&mut scratch, &cancel) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
    }
    IncomingResponse {
        body: if null_body { None } else { Some(body) },
        headers,
        status,
        status_text: message.status_text,
    }
}

/// Hands a response to callers that only take a `Response`; an unrepresentable status is an
/// [`UnsupportedHttpStatusError`].
pub fn to_web_response(
    incoming: IncomingResponse,
) -> Result<IncomingResponse, UnsupportedHttpStatusError> {
    if incoming.status < MIN_WEB_RESPONSE_STATUS || incoming.status > MAX_WEB_RESPONSE_STATUS {
        return Err(UnsupportedHttpStatusError {
            status: incoming.status,
        });
    }
    Ok(incoming)
}

/// Whether a status can be returned as a `Response` (the check of [`to_web_response`]).
pub(crate) fn is_web_response_status(status: u16) -> bool {
    (MIN_WEB_RESPONSE_STATUS..=MAX_WEB_RESPONSE_STATUS).contains(&status)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_statuses_are_ordinary_errors() {
        let incoming = IncomingResponse {
            status: 999,
            status_text: String::new(),
            headers: Headers::new(),
            body: None,
        };
        let error = to_web_response(incoming).expect_err("999");
        assert_eq!(
            error.to_string(),
            "HTTP response status 999 is outside 200-599 and cannot be returned as a fetch Response"
        );
        assert_eq!(
            UnsupportedHttpStatusError::CODE,
            "ZCODE_UNSUPPORTED_HTTP_STATUS"
        );
        let ok = IncomingResponse {
            status: 204,
            status_text: "No Content".into(),
            headers: Headers::new(),
            body: None,
        };
        assert_eq!(to_web_response(ok).expect("204").status, 204);
        assert!(is_web_response_status(599) && !is_web_response_status(199));
    }
}
