//! The `fetch` facade: what the ported code calls where the TypeScript code calls `fetch`.
//!
//! Replaces `globalThis.fetch` and `Response` as the adapters use them (`adapters/src/http`,
//! `adapters/src/network/proxy-fetch.ts`, the provider and MCP transports): methods, headers,
//! string, byte and form bodies, the three redirect modes, `status` / `headers` / `text()` /
//! `json()` / `bytes()`, and a streaming body. The transport is [`Client`]: proxies, TLS, DNS,
//! timeouts and cancellation are its business.
//!
//! The `signal` of a TypeScript `fetch` is the cancel token given to [`fetch`]; it stays in
//! force while the body is read, as an `AbortSignal` does.
//!
//! Differences from the WHATWG `fetch`:
//! - Any three-digit status is returned as it is. The TypeScript `new Response(...)` could not
//!   represent 1xx or 6xx statuses (`UnsupportedHttpStatusError`); a plain struct can.
//! - There is no cookie jar, cache or CORS: those are browser machinery.
//! - `redirect: "follow"` stops after 20 hops with `NetError::TooManyRedirects`; `"error"` fails
//!   with `NetError::Protocol`; `"manual"` returns the 3xx response itself (undici does the same
//!   in Node, where the opaque-redirect filtering of browsers does not apply).
//! - `text()`, `json()` and `bytes()` read at most [`FetchRequest::max_body_bytes`] bytes
//!   (default 256 MiB) and fail with `NetError::TooLarge` beyond that.
//! - An invalid JSON body is `NetError::Protocol` (the `SyntaxError` of `response.json()`).

use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use zc_rt::CancelToken;

use crate::body::Body;
use crate::client::{Client, Redirect, Request, Response};
use crate::error::{NetError, NetResult, Phase};
use crate::headers::Headers;
use crate::url::{Url, form_urlencode};

/// The most redirects that are followed.
const MAX_REDIRECTS: u8 = 20;
/// The default limit of [`FetchRequest::max_body_bytes`].
const DEFAULT_MAX_BODY_BYTES: usize = 256 * 1024 * 1024;
/// How much of a redirect's body is read so that its connection can be reused.
const REDIRECT_DRAIN_BYTES: usize = 16 * 1024;

/// What to do with a 3xx answer (`RequestInit.redirect`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RedirectMode {
    /// Follow up to 20 redirects (the default of `fetch`).
    #[default]
    Follow,
    /// Return the 3xx response itself.
    Manual,
    /// Fail on any redirect.
    Error,
}

/// A request body (`RequestInit.body`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchBody {
    /// Raw bytes (`Buffer`, `Uint8Array`, `ArrayBuffer`): no default content type.
    Bytes(Vec<u8>),
    /// A string: `Content-Type: text/plain;charset=UTF-8` unless the headers say otherwise.
    Text(String),
    /// `URLSearchParams`: `Content-Type: application/x-www-form-urlencoded;charset=UTF-8`.
    Form(Vec<(String, String)>),
}

/// The arguments of a `fetch` call.
#[derive(Debug, Clone)]
pub struct FetchRequest {
    /// The method; the usual ones are normalized to upper case, as `fetch` does.
    pub method: String,
    /// The absolute `http` or `https` URL.
    pub url: String,
    /// The request headers.
    pub headers: Headers,
    /// The body; `GET` and `HEAD` cannot have one.
    pub body: Option<FetchBody>,
    /// What to do with redirects.
    pub redirect: RedirectMode,
    /// A limit for the whole request, body included (a `signal` of `AbortSignal.timeout`).
    pub timeout: Option<Duration>,
    /// The most bytes `text()`, `json()` and `bytes()` read.
    pub max_body_bytes: usize,
}

impl FetchRequest {
    /// A request without headers or body, following redirects.
    pub fn new(method: &str, url: &str) -> FetchRequest {
        FetchRequest {
            method: method.to_string(),
            url: url.to_string(),
            headers: Headers::new(),
            body: None,
            redirect: RedirectMode::Follow,
            timeout: None,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
        }
    }

    /// `GET url`.
    pub fn get(url: &str) -> FetchRequest {
        FetchRequest::new("GET", url)
    }

    /// `POST url` with a body.
    pub fn post(url: &str, body: FetchBody) -> FetchRequest {
        FetchRequest {
            body: Some(body),
            ..FetchRequest::new("POST", url)
        }
    }

    /// Adds a header (replacing one of the same name).
    pub fn header(mut self, name: &str, value: &str) -> FetchRequest {
        self.headers.set(name, value);
        self
    }

    /// Sets the body to the serialization of `value` and the content type to `application/json`
    /// (`body: JSON.stringify(value), headers: { "content-type": "application/json" }`).
    pub fn json_body(mut self, value: &Value) -> FetchRequest {
        self.body = Some(FetchBody::Text(value.to_string()));
        self.headers.set("Content-Type", "application/json");
        self
    }

    /// Sets the redirect mode.
    pub fn redirect(mut self, mode: RedirectMode) -> FetchRequest {
        self.redirect = mode;
        self
    }
}

/// The result of a `fetch`: status, headers and a body that has not been read yet.
#[derive(Debug)]
pub struct FetchResponse {
    /// The status code.
    pub status: u16,
    /// The reason phrase as sent.
    pub status_text: String,
    /// The response headers.
    pub headers: Headers,
    /// The URL of the last request, after redirects.
    pub url: String,
    /// True when at least one redirect was followed.
    pub redirected: bool,
    body: Body,
    max_body_bytes: usize,
}

/// The text of a body: a leading UTF-8 byte order mark is dropped, invalid sequences become
/// U+FFFD (`TextDecoder` as `Response.text()` uses it).
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(bytes).into_owned()
}

impl FetchResponse {
    /// True for a status of 200 to 299.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// `response.bytes()`: the whole body.
    pub fn bytes(mut self) -> NetResult<Vec<u8>> {
        let limit = self.max_body_bytes;
        self.body.read_to_end(limit)
    }

    /// `response.text()`: the whole body as UTF-8 text.
    pub fn text(self) -> NetResult<String> {
        Ok(decode_text(&self.bytes()?))
    }

    /// `response.json()`: the whole body parsed as JSON.
    pub fn json(self) -> NetResult<Value> {
        let text = self.text()?;
        serde_json::from_str(&text).map_err(|err| {
            NetError::Protocol(format!("the response body is not valid JSON: {err}"))
        })
    }

    /// `response.body`: the body as a stream of chunks.
    pub fn into_stream(self) -> ByteStream {
        ByteStream {
            body: self.body,
            scratch: vec![0u8; 16 * 1024],
        }
    }

    /// The raw [`Body`], for readers that take one (`SseStream::new`).
    pub fn into_body(self) -> Body {
        self.body
    }

    /// The error of `response.ok === false`: `Err(NetError::Status)` for a status outside 2xx.
    pub fn error_for_status(self) -> NetResult<FetchResponse> {
        if self.ok() {
            return Ok(self);
        }
        Err(NetError::Status {
            status: self.status,
            status_text: self.status_text,
        })
    }
}

/// A response body read chunk by chunk (the port of `for await (const chunk of response.body)`).
#[derive(Debug)]
pub struct ByteStream {
    body: Body,
    scratch: Vec<u8>,
}

impl ByteStream {
    /// The next chunk, `Ok(None)` at the end of the body. `cancel` interrupts a blocked read; the
    /// token of the `fetch` call also stays in force.
    pub fn next(&mut self, cancel: &CancelToken) -> NetResult<Option<Vec<u8>>> {
        let count = self.body.read(&mut self.scratch, cancel)?;
        if count == 0 {
            return Ok(None);
        }
        Ok(Some(self.scratch[..count].to_vec()))
    }

    /// True once the body has been read to its end.
    pub fn is_finished(&self) -> bool {
        self.body.is_finished()
    }

    /// The underlying [`Body`].
    pub fn into_body(self) -> Body {
        self.body
    }
}

/// The methods `fetch` normalizes to upper case.
const NORMALIZED_METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "DELETE", "OPTIONS", "PATCH"];

fn normalize_method(method: &str) -> NetResult<String> {
    let trimmed = method.trim();
    if !crate::headers::is_valid_name(trimmed) {
        return Err(NetError::Protocol(format!(
            "{method:?} is not a valid HTTP method"
        )));
    }
    let upper = trimmed.to_ascii_uppercase();
    if matches!(upper.as_str(), "CONNECT" | "TRACE" | "TRACK") {
        return Err(NetError::Unsupported(format!(
            "the {upper} method is not allowed in fetch"
        )));
    }
    if NORMALIZED_METHODS.contains(&upper.as_str()) {
        return Ok(upper);
    }
    Ok(trimmed.to_string())
}

/// The origin that decides whether credentials may follow a redirect.
fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.hostname() == b.hostname()
        && a.port_or_default() == b.port_or_default()
}

fn is_redirect_status(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// What a request carries between hops of a redirect chain.
struct Hop {
    method: String,
    url: Url,
    headers: Headers,
    body: Vec<u8>,
}

/// Rewrites a hop for the redirect `status` to `next` (the fetch standard, "HTTP-redirect fetch").
fn redirect_hop(hop: &Hop, status: u16, next: Url) -> Hop {
    let mut headers = hop.headers.clone();
    let mut method = hop.method.clone();
    let mut body = hop.body.clone();
    let to_get = (matches!(status, 301 | 302) && method == "POST")
        || (status == 303 && method != "GET" && method != "HEAD");
    if to_get {
        method = "GET".to_string();
        body.clear();
        for name in [
            "content-encoding",
            "content-language",
            "content-location",
            "content-type",
        ] {
            headers.remove(name);
        }
    }
    if !same_origin(&hop.url, &next) {
        for name in ["authorization", "cookie", "proxy-authorization"] {
            headers.remove(name);
        }
    }
    Hop {
        method,
        url: next,
        headers,
        body,
    }
}

fn send_hop(
    client: &Client,
    hop: &Hop,
    timeout: Option<Duration>,
    cancel: &CancelToken,
) -> NetResult<Response> {
    let mut request = Request::new(&hop.method, hop.url.clone());
    request.headers = hop.headers.clone();
    request.body = hop.body.clone();
    request.redirect = Redirect::Manual;
    request.total_timeout = timeout;
    client.send(request, cancel)
}

/// Performs the request: `fetch(url, init)`.
///
/// Fails with `NetError::Cancelled` when `cancel` fires, `InvalidUrl` for a URL that is not an
/// absolute `http` or `https` URL, and with the transport's errors for everything that goes
/// wrong on the way. A 4xx or 5xx status is not an error (see [`FetchResponse::error_for_status`]).
pub fn fetch(
    client: &Client,
    request: FetchRequest,
    cancel: &CancelToken,
) -> NetResult<FetchResponse> {
    cancel.check()?;
    let url = Url::parse(&request.url)?;
    if !url.is_http() {
        return Err(NetError::Unsupported(format!(
            "fetch cannot load a {}: URL",
            url.scheme()
        )));
    }
    let method = normalize_method(&request.method)?;
    let mut headers = request.headers;
    headers.validate()?;
    let body = match request.body {
        None => Vec::new(),
        Some(_) if method == "GET" || method == "HEAD" => {
            return Err(NetError::Protocol(format!(
                "a {method} request cannot have a body"
            )));
        }
        Some(FetchBody::Bytes(bytes)) => bytes,
        Some(FetchBody::Text(text)) => {
            headers.set_if_absent("Content-Type", "text/plain;charset=UTF-8");
            text.into_bytes()
        }
        Some(FetchBody::Form(pairs)) => {
            headers.set_if_absent(
                "Content-Type",
                "application/x-www-form-urlencoded;charset=UTF-8",
            );
            form_urlencode(&pairs).into_bytes()
        }
    };
    headers.set_if_absent("Accept", "*/*");
    let mut hop = Hop {
        method,
        url,
        headers,
        body,
    };
    let mut redirects: u8 = 0;
    let clock = Arc::clone(&client.options().clock);
    let started = clock.now_ms();
    loop {
        // The limit covers the whole chain: each hop gets what is left of it.
        let remaining = match request.timeout {
            None => None,
            Some(total) => {
                let used = Duration::from_millis(clock.now_ms().saturating_sub(started));
                match total.checked_sub(used) {
                    Some(left) if !left.is_zero() => Some(left),
                    _ => return Err(NetError::Timeout(Phase::Total)),
                }
            }
        };
        let response = send_hop(client, &hop, remaining, cancel)?;
        let location = response.headers.get("location").map(str::to_string);
        let (true, Some(location)) = (is_redirect_status(response.status), location) else {
            return Ok(finish(response, redirects > 0, request.max_body_bytes));
        };
        match request.redirect {
            RedirectMode::Manual => {
                return Ok(finish(response, redirects > 0, request.max_body_bytes));
            }
            RedirectMode::Error => {
                return Err(NetError::Protocol(format!(
                    "unexpected redirect ({}) to {location}",
                    response.status
                )));
            }
            RedirectMode::Follow => {}
        }
        if redirects >= MAX_REDIRECTS {
            return Err(NetError::TooManyRedirects {
                limit: MAX_REDIRECTS,
            });
        }
        let next = hop.url.join(&location)?;
        if !next.is_http() {
            return Err(NetError::Unsupported(format!(
                "a redirect to a {}: URL cannot be followed",
                next.scheme()
            )));
        }
        let status = response.status;
        let mut redirect_body = response.body;
        // Reading a little of the body lets the connection go back to the pool.
        let _ = redirect_body.read_to_end_with(REDIRECT_DRAIN_BYTES, cancel);
        redirects += 1;
        hop = redirect_hop(&hop, status, next);
    }
}

fn finish(response: Response, redirected: bool, max_body_bytes: usize) -> FetchResponse {
    FetchResponse {
        status: response.status,
        status_text: response.status_text,
        headers: response.headers,
        url: response.url.href(),
        redirected: redirected || response.redirected,
        body: response.body,
        max_body_bytes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ClientOptions;
    use crate::server::testing::Origin;
    use crate::server::{IncomingRequest, ResponseWriter};
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Instant;
    use zc_rt::CancelReason;

    fn client() -> Client {
        Client::new(ClientOptions::default())
    }

    fn never() -> CancelToken {
        CancelToken::new()
    }

    fn describe(
        request: &mut IncomingRequest<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> NetResult<()> {
        let body = request.read_body_text()?;
        let reply = json!({
            "method": request.method,
            "target": request.target,
            "contentType": request.header("content-type"),
            "authorization": request.header("authorization"),
            "accept": request.header("accept"),
            "body": body,
        });
        response.send_json(&reply)
    }

    #[test]
    fn get_returns_status_headers_text_json_and_bytes() {
        let origin = Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| match request
                .path()
            {
                "/text" => {
                    response.header("X-Custom", "one");
                    response.headers_mut().append("X-Custom", "two");
                    response.send_text("plain \u{e9}")
                }
                "/json" => response.send_json(&json!({"a": [1, 2, {"b": null}]})),
                "/bytes" => response.send([0u8, 159, 146, 150]),
                _ => response.status(404).send_text("nothing here"),
            },
        );
        let http = client();
        let reply = fetch(&http, FetchRequest::get(&origin.url("/text")), &never()).expect("fetch");
        assert_eq!(
            (reply.status, reply.status_text.as_str(), reply.ok()),
            (200, "OK", true)
        );
        assert_eq!(
            reply.headers.get_combined("x-custom").as_deref(),
            Some("one, two")
        );
        assert_eq!(reply.url, origin.url("/text"));
        assert!(!reply.redirected);
        assert_eq!(reply.text().expect("text"), "plain \u{e9}");
        let reply = fetch(&http, FetchRequest::get(&origin.url("/json")), &never()).expect("fetch");
        assert_eq!(
            reply.json().expect("json"),
            json!({"a": [1, 2, {"b": null}]})
        );
        let reply =
            fetch(&http, FetchRequest::get(&origin.url("/bytes")), &never()).expect("fetch");
        assert_eq!(reply.bytes().expect("bytes"), vec![0u8, 159, 146, 150]);
        let missing =
            fetch(&http, FetchRequest::get(&origin.url("/nope")), &never()).expect("fetch");
        assert_eq!((missing.status, missing.ok()), (404, false));
        let err = missing.error_for_status().expect_err("404");
        assert!(matches!(err, NetError::Status { status: 404, .. }), "{err}");
    }

    #[test]
    fn text_decoding_drops_a_byte_order_mark_and_repairs_invalid_utf8() {
        assert_eq!(decode_text(b"\xef\xbb\xbfhi"), "hi");
        assert_eq!(decode_text(b"a\xffb"), "a\u{fffd}b");
        assert_eq!(decode_text(b""), "");
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send(b"\xef\xbb\xbf{\"k\": 1}".as_slice())
            },
        );
        let reply = fetch(&client(), FetchRequest::get(&origin.url("/")), &never()).expect("fetch");
        assert_eq!(
            reply.json().expect("a BOM does not break the JSON"),
            json!({"k": 1})
        );
    }

    #[test]
    fn invalid_json_is_a_protocol_error_and_empty_bodies_are_empty() {
        let origin = Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| match request
                .path()
            {
                "/empty" => response.status(204).send(""),
                _ => response.send_text("{not json"),
            },
        );
        let http = client();
        let reply = fetch(&http, FetchRequest::get(&origin.url("/bad")), &never()).expect("fetch");
        let err = reply.json().expect_err("invalid");
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        let reply =
            fetch(&http, FetchRequest::get(&origin.url("/empty")), &never()).expect("fetch");
        assert_eq!(reply.status, 204);
        assert_eq!(reply.text().expect("text"), "");
    }

    #[test]
    fn bodies_get_the_default_content_types_of_fetch() {
        let origin = Origin::start(describe);
        let http = client();
        let call = |request: FetchRequest| -> Value {
            fetch(&http, request, &never())
                .expect("fetch")
                .json()
                .expect("json")
        };
        let text = call(FetchRequest::post(
            &origin.url("/p"),
            FetchBody::Text("a=1".into()),
        ));
        assert_eq!(text["method"], "POST");
        assert_eq!(text["contentType"], "text/plain;charset=UTF-8");
        assert_eq!(text["body"], "a=1");
        assert_eq!(text["accept"], "*/*");
        let form = call(FetchRequest::post(
            &origin.url("/p"),
            FetchBody::Form(vec![
                ("q".into(), "a b".into()),
                ("x".into(), "\u{e9}&".into()),
            ]),
        ));
        assert_eq!(
            form["contentType"],
            "application/x-www-form-urlencoded;charset=UTF-8"
        );
        assert_eq!(form["body"], "q=a+b&x=%C3%A9%26");
        let bytes = call(FetchRequest::post(
            &origin.url("/p"),
            FetchBody::Bytes(b"raw".to_vec()),
        ));
        assert_eq!(bytes["contentType"], Value::Null);
        assert_eq!(bytes["body"], "raw");
        let explicit = call(
            FetchRequest::post(&origin.url("/p"), FetchBody::Text("{}".into()))
                .header("content-type", "application/vnd.api+json")
                .header("Accept", "application/json"),
        );
        assert_eq!(explicit["contentType"], "application/vnd.api+json");
        assert_eq!(explicit["accept"], "application/json");
        let json_body =
            call(FetchRequest::new("put", &origin.url("/p")).json_body(&json!({"k": [1]})));
        assert_eq!(
            (
                json_body["method"].as_str(),
                json_body["contentType"].as_str()
            ),
            (Some("PUT"), Some("application/json"))
        );
        assert_eq!(json_body["body"], "{\"k\":[1]}");
        let empty = call(FetchRequest::new("DELETE", &origin.url("/p")));
        assert_eq!(
            (empty["method"].as_str(), empty["body"].as_str()),
            (Some("DELETE"), Some(""))
        );
    }

    #[test]
    fn requests_that_fetch_refuses_are_refused_before_anything_is_sent() {
        let reached = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&reached);
        let origin = Origin::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                seen.store(true, Ordering::SeqCst);
                response.send_text("hit")
            },
        );
        let http = client();
        let url = origin.url("/");
        let get_with_body = FetchRequest {
            body: Some(FetchBody::Text("x".into())),
            ..FetchRequest::get(&url)
        };
        assert!(matches!(
            fetch(&http, get_with_body, &never()),
            Err(NetError::Protocol(_))
        ));
        let head_with_body = FetchRequest {
            body: Some(FetchBody::Text("x".into())),
            ..FetchRequest::new("HEAD", &url)
        };
        assert!(matches!(
            fetch(&http, head_with_body, &never()),
            Err(NetError::Protocol(_))
        ));
        for method in ["CONNECT", "trace", "TRACK"] {
            let err =
                fetch(&http, FetchRequest::new(method, &url), &never()).expect_err("forbidden");
            assert!(matches!(err, NetError::Unsupported(_)), "{method}: {err}");
        }
        for method in ["", "GE T", "G\r\nET"] {
            let err = fetch(&http, FetchRequest::new(method, &url), &never()).expect_err("invalid");
            assert!(matches!(err, NetError::Protocol(_)), "{method:?}: {err}");
        }
        for bad in ["", "not a url", "/relative", "example.com/x"] {
            let err = fetch(&http, FetchRequest::get(bad), &never()).expect_err("invalid url");
            assert!(matches!(err, NetError::InvalidUrl(_)), "{bad:?}: {err}");
        }
        for other in [
            "ftp://example.com/",
            "file:///etc/hostname",
            "data:text/plain,hi",
            "ws://example.com/",
        ] {
            let err = fetch(&http, FetchRequest::get(other), &never()).expect_err("scheme");
            assert!(matches!(err, NetError::Unsupported(_)), "{other}: {err}");
        }
        let injected = FetchRequest::get(&url).header("X-Evil", "a\r\nInjected: 1");
        assert!(matches!(
            fetch(&http, injected, &never()),
            Err(NetError::Protocol(_))
        ));
        let cancelled = never();
        cancelled.cancel(CancelReason::User);
        assert!(
            fetch(&http, FetchRequest::get(&url), &cancelled)
                .expect_err("cancelled")
                .is_cancelled()
        );
        assert!(
            !reached.load(Ordering::SeqCst),
            "nothing may have reached the server"
        );
    }

    fn redirecting(
        request: &mut IncomingRequest<'_>,
        response: &mut ResponseWriter<'_>,
    ) -> NetResult<()> {
        let target = |location: &str, status: u16, response: &mut ResponseWriter<'_>| {
            response.status(status);
            response.header("Location", location);
            response.send_text("moved")
        };
        match request.path() {
            "/301" => target("/final", 301, response),
            "/302" => target("/final?from=302", 302, response),
            "/303" => target("/final", 303, response),
            "/307" => target("/final", 307, response),
            "/308" => target("/final", 308, response),
            "/loop" => target("/loop", 302, response),
            "/chain/1" => target("/chain/2", 302, response),
            "/chain/2" => target("/final", 302, response),
            "/nolocation" => response.status(302).send_text("no location"),
            "/final" => describe(request, response),
            _ => response.status(404).send_text("unknown"),
        }
    }

    #[test]
    fn follow_applies_the_method_and_body_rules_of_each_redirect_status() {
        let origin = Origin::start(redirecting);
        let http = client();
        let post = |path: &str, method: &str| {
            let request = FetchRequest::new(method, &origin.url(path))
                .json_body(&json!({"k": 1}))
                .header("Authorization", "Bearer secret");
            fetch(&http, request, &never()).expect("fetch")
        };
        for (path, method, expect_method, keeps_body) in [
            ("/301", "POST", "GET", false),
            ("/302", "POST", "GET", false),
            ("/303", "POST", "GET", false),
            ("/303", "PUT", "GET", false),
            ("/307", "POST", "POST", true),
            ("/308", "PUT", "PUT", true),
            ("/301", "PUT", "PUT", true),
            ("/302", "DELETE", "DELETE", true),
        ] {
            let reply = post(path, method);
            assert!(reply.redirected, "{path}");
            assert!(reply.url.contains("/final"), "{path}: {}", reply.url);
            let seen = reply.json().expect("json");
            assert_eq!(seen["method"], expect_method, "{path} {method}");
            assert_eq!(
                seen["body"] == "{\"k\":1}",
                keeps_body,
                "{path} {method}: {seen}"
            );
            assert_eq!(
                seen["contentType"].is_string(),
                keeps_body,
                "{path} {method}"
            );
            assert_eq!(
                seen["authorization"], "Bearer secret",
                "same-origin keeps credentials"
            );
        }
        let chain =
            fetch(&http, FetchRequest::get(&origin.url("/chain/1")), &never()).expect("fetch");
        assert!(chain.redirected && chain.url.ends_with("/final"));
        let query = fetch(&http, FetchRequest::get(&origin.url("/302")), &never()).expect("fetch");
        assert!(query.url.ends_with("/final?from=302"), "{}", query.url);
    }

    #[test]
    fn manual_returns_the_redirect_error_fails_and_follow_gives_up_after_20() {
        let origin = Origin::start(redirecting);
        let http = client();
        let manual = fetch(
            &http,
            FetchRequest::get(&origin.url("/302")).redirect(RedirectMode::Manual),
            &never(),
        )
        .expect("fetch");
        assert_eq!(
            (manual.status, manual.headers.get("location")),
            (302, Some("/final?from=302"))
        );
        assert!(!manual.redirected);
        assert_eq!(manual.text().expect("body"), "moved");
        let err = fetch(
            &http,
            FetchRequest::get(&origin.url("/302")).redirect(RedirectMode::Error),
            &never(),
        )
        .expect_err("redirect");
        assert!(matches!(err, NetError::Protocol(_)), "{err}");
        let err =
            fetch(&http, FetchRequest::get(&origin.url("/loop")), &never()).expect_err("loop");
        assert!(
            matches!(err, NetError::TooManyRedirects { limit: 20 }),
            "{err}"
        );
        let plain = fetch(
            &http,
            FetchRequest::get(&origin.url("/nolocation")),
            &never(),
        )
        .expect("fetch");
        assert_eq!(
            plain.status, 302,
            "a redirect without Location is an ordinary response"
        );
        let error_mode = fetch(
            &http,
            FetchRequest::get(&origin.url("/nolocation")).redirect(RedirectMode::Error),
            &never(),
        )
        .expect("fetch");
        assert_eq!(error_mode.status, 302);
    }

    #[test]
    fn credentials_do_not_follow_a_redirect_to_another_origin() {
        let other = Origin::start(describe);
        let target = other.url("/landed");
        let origin = Origin::start(
            move |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.status(307);
                response.header("Location", &target);
                response.send_text("away")
            },
        );
        let request = FetchRequest::post(&origin.url("/start"), FetchBody::Text("keep".into()))
            .header("Authorization", "Bearer secret")
            .header("Cookie", "a=b")
            .header("Proxy-Authorization", "Basic eHg6eHg=")
            .header("X-Keep", "yes");
        let reply = fetch(&client(), request, &never()).expect("fetch");
        assert_eq!(reply.url, other.url("/landed"));
        let seen = reply.json().expect("json");
        assert_eq!(seen["method"], "POST");
        assert_eq!(seen["body"], "keep");
        assert_eq!(seen["authorization"], Value::Null);
    }

    #[test]
    fn a_redirect_to_a_non_http_url_is_not_followed() {
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.status(302);
                response.header("Location", "ftp://example.com/file");
                response.send_text("")
            },
        );
        let err =
            fetch(&client(), FetchRequest::get(&origin.url("/")), &never()).expect_err("scheme");
        assert!(matches!(err, NetError::Unsupported(_)), "{err}");
    }

    #[test]
    fn the_body_streams_chunk_by_chunk_while_the_server_is_still_sending() {
        let gate = Arc::new(AtomicBool::new(false));
        let opened = Arc::clone(&gate);
        let origin = Origin::start(
            move |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.start_sse()?;
                response.send_event(None, "first", None)?;
                for _ in 0..400 {
                    if opened.load(Ordering::SeqCst) {
                        break;
                    }
                    request.cancel().wait(Duration::from_millis(5));
                }
                response.send_event(None, "second", None)
            },
        );
        let reply = fetch(
            &client(),
            FetchRequest::get(&origin.url("/events")),
            &never(),
        )
        .expect("fetch");
        assert_eq!(
            reply.headers.get("content-type"),
            Some("text/event-stream; charset=utf-8")
        );
        let mut stream = reply.into_stream();
        let first = stream.next(&never()).expect("chunk").expect("data");
        assert_eq!(first, b"data: first\n\n");
        gate.store(true, Ordering::SeqCst);
        let second = stream.next(&never()).expect("chunk").expect("data");
        assert_eq!(second, b"data: second\n\n");
        assert_eq!(stream.next(&never()).expect("end"), None);
        assert!(stream.is_finished());
    }

    #[test]
    fn cancelling_the_token_interrupts_a_blocked_fetch_and_a_blocked_body_read() {
        let origin = Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                if request.path() == "/head" {
                    request.cancel().wait(Duration::from_secs(10));
                    return response.send_text("too late");
                }
                response.start_stream()?;
                response.write_chunk(b"first")?;
                request.cancel().wait(Duration::from_secs(10));
                response.write_chunk(b"never")
            },
        );
        let http = client();
        let cancel = never();
        let remote = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let err =
            fetch(&http, FetchRequest::get(&origin.url("/head")), &cancel).expect_err("cancelled");
        assert!(err.is_cancelled(), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        canceller.join().expect("canceller");

        let cancel = never();
        let reply =
            fetch(&http, FetchRequest::get(&origin.url("/body")), &cancel).expect("head arrives");
        let remote = cancel.clone();
        let canceller = thread::spawn(move || {
            thread::sleep(Duration::from_millis(40));
            remote.cancel(CancelReason::User);
        });
        let started = Instant::now();
        let mut stream = reply.into_stream();
        assert_eq!(
            stream.next(&never()).expect("first").as_deref(),
            Some(&b"first"[..])
        );
        let err = stream
            .next(&never())
            .expect_err("cancelled while waiting for the next chunk");
        assert!(err.is_cancelled(), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(200),
            "{:?}",
            started.elapsed()
        );
        canceller.join().expect("canceller");
    }

    #[test]
    fn the_timeout_covers_the_whole_request_and_zero_is_immediate() {
        let origin = Origin::start(
            |request: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                request.cancel().wait(Duration::from_secs(10));
                response.send_text("late")
            },
        );
        let http = client();
        let request = FetchRequest {
            timeout: Some(Duration::from_millis(80)),
            ..FetchRequest::get(&origin.url("/"))
        };
        let started = Instant::now();
        let err = fetch(&http, request, &never()).expect_err("timeout");
        assert!(matches!(err, NetError::Timeout(_)), "{err}");
        assert!(
            started.elapsed() < Duration::from_millis(400),
            "{:?}",
            started.elapsed()
        );
        let request = FetchRequest {
            timeout: Some(Duration::ZERO),
            ..FetchRequest::get(&origin.url("/"))
        };
        assert!(matches!(
            fetch(&http, request, &never()),
            Err(NetError::Timeout(Phase::Total))
        ));
    }

    #[test]
    fn bodies_over_the_configured_limit_fail_with_too_large() {
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send(vec![b'x'; 2000])
            },
        );
        let http = client();
        let limited = FetchRequest {
            max_body_bytes: 1000,
            ..FetchRequest::get(&origin.url("/"))
        };
        let err = fetch(&http, limited, &never())
            .expect("fetch")
            .text()
            .expect_err("too large");
        assert!(matches!(err, NetError::TooLarge { limit: 1000 }), "{err}");
        let enough = FetchRequest {
            max_body_bytes: 2000,
            ..FetchRequest::get(&origin.url("/"))
        };
        assert_eq!(
            fetch(&http, enough, &never())
                .expect("fetch")
                .bytes()
                .expect("fits")
                .len(),
            2000
        );
    }

    #[test]
    fn head_requests_have_headers_and_an_empty_body() {
        let origin = Origin::start(
            |_: &mut IncomingRequest<'_>, response: &mut ResponseWriter<'_>| {
                response.send("0123456789")
            },
        );
        let reply = fetch(
            &client(),
            FetchRequest::new("head", &origin.url("/")),
            &never(),
        )
        .expect("fetch");
        assert_eq!(reply.headers.get("content-length"), Some("10"));
        assert_eq!(reply.bytes().expect("body"), Vec::<u8>::new());
    }

    #[test]
    fn a_dead_port_is_a_connect_error_with_a_node_style_code() {
        let port = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
            listener.local_addr().expect("addr").port()
        };
        let err = fetch(
            &client(),
            FetchRequest::get(&format!("http://127.0.0.1:{port}/")),
            &never(),
        )
        .expect_err("refused");
        assert_eq!(err.code(), "ECONNREFUSED", "{err}");
    }
}
