//! The `fetch` seam: what every provider calls to send its HTTP request.
//!
//! In TypeScript each provider factory takes `fetch?: typeof globalThis.fetch`, and ZCodium passes
//! a stack of wrappers (endpoint routing, request security, business-error detection, model option
//! maps, JSON compat fixes, proxies). Here the seam is the [`Fetch`] trait: a wrapper owns the next
//! `Arc<dyn Fetch>` and may rewrite the request (URL, headers, body text), replace the response
//! (status, headers, body), wrap the body stream ([`ResponseBody`]) or fail with its own error
//! (`AiError::Custom`, passed through the SDK unchanged).
//!
//! [`NetFetch`] is the default implementation over `zc_net` (the `globalThis.fetch` of Node).
//! [`CannedFetch`] serves prepared responses and records requests: the test double the
//! differential tests use, also useful to the adapters lanes.
//!
//! The request headers arrive exactly as `postToApi` hands them to `fetch`: lowercase names in the
//! order of `Object.fromEntries(new Headers(...).entries())` (sorted by name).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use zc_net::client::Client;
use zc_net::fetch::{FetchBody, FetchRequest as NetFetchRequest, RedirectMode};
use zc_net::headers::Headers;
use zc_rt::CancelToken;

use crate::error::{AiError, NamedError};

/// An outgoing request (`fetch(url, { method, headers, body, signal })`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchRequest {
    /// The absolute URL.
    pub url: String,
    /// The method (`POST` for every model call).
    pub method: String,
    /// The headers, in the order they are sent.
    pub headers: Vec<(String, String)>,
    /// The body text (`init.body`, always a string for JSON calls).
    pub body: Option<String>,
}

impl FetchRequest {
    /// The value of a header (case-insensitive), first occurrence.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

/// A response body: a stream of bytes read with a cancel token.
pub trait ResponseBody: Send {
    /// Reads into `buf`; `Ok(0)` at the end. Returns `Err(AiError::Cancelled)` promptly once
    /// `cancel` fires; any other error ends the body (the `ReadableStream` errored).
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError>;
}

/// A body held in memory (`new Response(text)`), optionally served in slices of `chunk` bytes.
pub struct BytesBody {
    data: Vec<u8>,
    position: usize,
    chunk: usize,
}

impl BytesBody {
    /// The whole body in one read.
    pub fn new(data: Vec<u8>) -> BytesBody {
        BytesBody {
            data,
            position: 0,
            chunk: usize::MAX,
        }
    }

    /// The body in reads of at most `chunk` bytes (0 means one read).
    pub fn chunked(data: Vec<u8>, chunk: usize) -> BytesBody {
        BytesBody {
            data,
            position: 0,
            chunk: if chunk == 0 { usize::MAX } else { chunk },
        }
    }
}

impl ResponseBody for BytesBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        cancel.check()?;
        let rest = &self.data[self.position..];
        let count = rest.len().min(buf.len()).min(self.chunk);
        buf[..count].copy_from_slice(&rest[..count]);
        self.position += count;
        Ok(count)
    }
}

/// A response (`Response`): status, headers and an unread body.
pub struct FetchResponse {
    /// The status code.
    pub status: u16,
    /// The reason phrase.
    pub status_text: String,
    /// The headers as received.
    pub headers: Headers,
    /// The body.
    pub body: Box<dyn ResponseBody>,
}

impl std::fmt::Debug for FetchResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchResponse")
            .field("status", &self.status)
            .field("status_text", &self.status_text)
            .field("headers", &self.headers)
            .finish_non_exhaustive()
    }
}

impl FetchResponse {
    /// `response.ok`.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Reads the whole body (at most `limit` bytes; more fails like `readResponseWithSizeLimit`).
    pub fn read_all(&mut self, limit: usize, cancel: &CancelToken) -> Result<Vec<u8>, AiError> {
        read_body_to_end(self.body.as_mut(), limit, cancel)
    }

    /// `Object.fromEntries([...response.headers])`: lowercase names, sorted, repeated names
    /// combined with `", "` (`set-cookie` keeps its last value, as `fromEntries` does).
    pub fn header_record(&self) -> Vec<(String, String)> {
        let mut record: Vec<(String, String)> = Vec::new();
        for (name, value) in self.headers.iter() {
            let lower = name.to_ascii_lowercase();
            match record.iter_mut().find(|(key, _)| *key == lower) {
                Some((key, joined)) if key != "set-cookie" => {
                    joined.push_str(", ");
                    joined.push_str(value);
                }
                Some((_, last)) => *last = value.to_string(),
                None => record.push((lower, value.to_string())),
            }
        }
        record.sort_by(|a, b| a.0.cmp(&b.0));
        record
    }
}

/// Reads a body to its end with a size limit.
pub fn read_body_to_end(
    body: &mut dyn ResponseBody,
    limit: usize,
    cancel: &CancelToken,
) -> Result<Vec<u8>, AiError> {
    let mut out = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    loop {
        let count = body.read(&mut buf, cancel)?;
        if count == 0 {
            return Ok(out);
        }
        if out.len() + count > limit {
            return Err(AiError::Message(format!(
                "Response body exceeds the size limit of {limit} bytes"
            )));
        }
        out.extend_from_slice(&buf[..count]);
    }
}

/// The `fetch` function a provider calls.
pub trait Fetch: Send + Sync {
    /// Sends `request`; returns once the response headers arrived. A network failure is
    /// `AiError::Custom` holding the `zc_net::error::NetError` (the TypeScript `TypeError("fetch
    /// failed", { cause })`); the HTTP layer turns it into a retryable `APICallError`.
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError>;
}

/// A shared `fetch`.
pub type SharedFetch = Arc<dyn Fetch>;

/// A network failure of a `fetch` implementation: the `TypeError("fetch failed")` with its
/// `cause` (the message after `Cannot connect to API: `).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchFailed {
    /// The cause's message.
    pub cause: String,
}

impl std::fmt::Display for FetchFailed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("fetch failed")
    }
}

impl std::error::Error for FetchFailed {}

/// The default `fetch` over the `zc_net` client.
#[derive(Debug, Clone)]
pub struct NetFetch {
    client: Client,
}

impl NetFetch {
    /// A `fetch` that sends through `client` (proxies, TLS and timeouts are the client's).
    pub fn new(client: Client) -> NetFetch {
        NetFetch { client }
    }
}

struct NetBody {
    body: zc_net::body::Body,
}

impl ResponseBody for NetBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        self.body.read(buf, cancel).map_err(net_error)
    }
}

fn net_error(error: zc_net::error::NetError) -> AiError {
    match error {
        zc_net::error::NetError::Cancelled(reason) => AiError::Cancelled(reason),
        other => AiError::custom(FetchFailed {
            cause: other.to_string(),
        }),
    }
}

impl Fetch for NetFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let mut net = NetFetchRequest::new(&request.method, &request.url);
        for (name, value) in &request.headers {
            net.headers.append(name.clone(), value.clone());
        }
        net.body = request.body.map(|text| FetchBody::Bytes(text.into_bytes()));
        net.redirect = RedirectMode::Follow;
        let response = zc_net::fetch::fetch(&self.client, net, cancel).map_err(net_error)?;
        Ok(FetchResponse {
            status: response.status,
            status_text: response.status_text.clone(),
            headers: response.headers.clone(),
            body: Box::new(NetBody {
                body: response.into_body(),
            }),
        })
    }
}

/// A prepared response of [`CannedFetch`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Canned {
    /// A response whose body is served in reads of `split` bytes (0 = one read). With
    /// `error_after_reads`, the body fails with `error` after that many reads; with `hang`, the
    /// body blocks after its last byte until the request is cancelled.
    Response {
        /// The status.
        status: u16,
        /// The reason phrase.
        status_text: String,
        /// The headers.
        headers: Vec<(String, String)>,
        /// The body.
        body: Vec<u8>,
        /// The read size.
        split: usize,
        /// Fail after this many reads.
        error_after_reads: Option<usize>,
        /// The error of `error_after_reads` (`name`, `message`).
        error: Option<(String, String)>,
        /// Block at the end until cancelled.
        hang: bool,
    },
    /// `fetch` itself throws an error with this `name` and `message`.
    Throw {
        /// The error name.
        name: String,
        /// The error message.
        message: String,
    },
    /// `fetch` fails like a refused connection (`TypeError: fetch failed` with this cause).
    NetworkFailure {
        /// The cause's message.
        cause: String,
    },
}

impl Canned {
    /// A 200 response with a body and headers, in one read.
    pub fn ok(headers: &[(&str, &str)], body: &str) -> Canned {
        Canned::response(200, "OK", headers, body)
    }

    /// A response with the given status.
    pub fn response(
        status: u16,
        status_text: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> Canned {
        Canned::Response {
            status,
            status_text: status_text.into(),
            headers: headers
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            body: body.as_bytes().to_vec(),
            split: 0,
            error_after_reads: None,
            error: None,
            hang: false,
        }
    }
}

struct CannedBody {
    data: Vec<u8>,
    position: usize,
    split: usize,
    reads: usize,
    error_after_reads: Option<usize>,
    error: Option<(String, String)>,
    hang: bool,
}

impl ResponseBody for CannedBody {
    fn read(&mut self, buf: &mut [u8], cancel: &CancelToken) -> Result<usize, AiError> {
        cancel.check()?;
        if Some(self.reads) == self.error_after_reads {
            let (name, message) = self.error.clone().unwrap_or_default();
            return Err(AiError::custom(NamedError::new(name, message)));
        }
        let rest = self.data.len() - self.position;
        if rest == 0 {
            if self.hang {
                cancel.wait(std::time::Duration::from_secs(3600));
                cancel.check()?;
            }
            return Ok(0);
        }
        let split = if self.split == 0 {
            usize::MAX
        } else {
            self.split
        };
        let count = rest.min(buf.len()).min(split);
        buf[..count].copy_from_slice(&self.data[self.position..self.position + count]);
        self.position += count;
        self.reads += 1;
        Ok(count)
    }
}

/// A `fetch` that answers with prepared responses (the last one repeats) and records every
/// request.
#[derive(Default)]
pub struct CannedFetch {
    responses: Mutex<VecDeque<Canned>>,
    last: Mutex<Option<Canned>>,
    requests: Mutex<Vec<FetchRequest>>,
}

impl CannedFetch {
    /// A fetch with these responses, served in order.
    pub fn new(responses: Vec<Canned>) -> Arc<CannedFetch> {
        Arc::new(CannedFetch {
            responses: Mutex::new(responses.into()),
            last: Mutex::new(None),
            requests: Mutex::new(Vec::new()),
        })
    }

    /// The requests received so far.
    pub fn requests(&self) -> Vec<FetchRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Fetch for CannedFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        self.requests
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push(request);
        cancel.check()?;
        let next = self
            .responses
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .pop_front();
        let canned = {
            let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(next) = next {
                *last = Some(next);
            }
            last.clone()
        };
        let Some(canned) = canned else {
            return Err(AiError::Message("CannedFetch has no response".into()));
        };
        match canned {
            Canned::Throw { name, message } => Err(AiError::custom(NamedError::new(name, message))),
            Canned::NetworkFailure { cause } => Err(AiError::custom(FetchFailed { cause })),
            Canned::Response {
                status,
                status_text,
                headers,
                body,
                split,
                error_after_reads,
                error,
                hang,
            } => {
                let mut list = Headers::new();
                for (name, value) in headers {
                    list.append(name, value);
                }
                Ok(FetchResponse {
                    status,
                    status_text,
                    headers: list,
                    body: Box::new(CannedBody {
                        data: body,
                        position: 0,
                        split,
                        reads: 0,
                        error_after_reads,
                        error,
                        hang,
                    }),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canned_fetch_records_and_repeats_the_last_response() {
        let fetch = CannedFetch::new(vec![Canned::ok(&[("Content-Type", "text/plain")], "hello")]);
        let cancel = CancelToken::new();
        for _ in 0..2 {
            let request = FetchRequest {
                url: "http://x/".into(),
                method: "POST".into(),
                headers: vec![("a".into(), "1".into())],
                body: Some("{}".into()),
            };
            let mut response = fetch.fetch(request, &cancel).expect("canned response");
            assert_eq!(
                response.header_record(),
                vec![("content-type".into(), "text/plain".into())]
            );
            assert_eq!(response.read_all(100, &cancel).expect("body"), b"hello");
        }
        assert_eq!(fetch.requests().len(), 2);
    }

    #[test]
    fn header_record_sorts_and_combines() {
        let response = FetchResponse {
            status: 200,
            status_text: "OK".into(),
            headers: Headers::from_pairs([("X-B", "1"), ("a", "2"), ("x-b", "3")]),
            body: Box::new(BytesBody::new(Vec::new())),
        };
        assert_eq!(
            response.header_record(),
            vec![
                ("a".to_string(), "2".to_string()),
                ("x-b".to_string(), "1, 3".to_string())
            ]
        );
    }

    #[test]
    fn chunked_body_and_cancellation() {
        let mut body = BytesBody::chunked(b"abcdef".to_vec(), 4);
        let cancel = CancelToken::new();
        let mut buf = [0u8; 16];
        assert_eq!(body.read(&mut buf, &cancel).expect("read"), 4);
        cancel.cancel(zc_rt::CancelReason::User);
        assert!(matches!(
            body.read(&mut buf, &cancel),
            Err(AiError::Cancelled(_))
        ));
    }
}
