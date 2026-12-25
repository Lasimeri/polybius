//! Port of `packages/services/src/bots/providers/providerRequest.ts` (80 lines): a request to the
//! interface of a bot's provider, with a limit of time that covers the answer's body too.
//!
//! NO TEXT OF THIS FILE NAMES AN ADDRESS: the address of a bot holds the bot's token in its path.
//! [`BotProviderRequestError`] therefore carries no text of the network layer, and the caller's
//! `FetchRequest` is never formatted here, for its own debug text keeps the path.
//!
//! NO DEBUG: [`BotProviderJsonResponse`] holds a free payload. [`BotProviderRequestError`] must have
//! one as an error; it is written by hand and says what its message says.
//!
//! The header `x-tt-logid` (line 77) is the one vendor's name in the file: it is a header of an
//! answer, no host, and the original reads it from the answer of every provider.
//!
//! Differences:
//! - RECORDED DEVIATION: an answer that is no JSON (line 73 throws the engine's error on) is told as
//!   "the answer of N bytes is not valid JSON". The engine's text quotes a piece of the answer.
//! - RECORDED DEVIATION: an address that does not parse or that holds a user name, and a header whose
//!   value holds a line break, are told without the address and the value; the original's texts
//!   quote both, the bot's token with them.
//! - The payload is a JSON value; the original casts it to the caller's type without a check.
//! - The caller's `signal` is the cancel token, and its firing is
//!   [`BotProviderRequestError::Cancelled`].
//! - An answer above the network layer's limit for a body fails as one that breaks off.
//!
//! Proven by the 72 `provider` rows of lanes/t26/network_probe.out, which hold the 4 cases of the
//! original's botsProviderRequest.test.ts (node 26.15.0; 24.14.0, which the original pins, is not
//! measured).

use std::error::Error;
use std::fmt;
use std::time::Duration;

use serde_json::Value;
use zc_json::js_parse::js_json_parse;
use zc_net::client::Client;
use zc_net::error::{NetError, Phase};
use zc_net::fetch::{FetchRequest, FetchResponse, decode_text, fetch};
use zc_net::url::Url;
use zc_rt::{CancelReason, CancelToken};

const BOT_PROVIDER_REQUEST_TIMEOUT_MS: u64 = 15_000;

/// A provider's answer with its payload.
#[derive(Clone, PartialEq)]
pub struct BotProviderJsonResponse {
    /// Whether the status is one of success.
    pub ok: bool,
    /// The status.
    pub status: u16,
    /// The body as JSON; none when it is empty, or no JSON beside a status of failure.
    pub payload: Option<Value>,
    /// The provider's own id of the answer, for a report to it.
    pub response_log_id: Option<String>,
}

/// A provider's answer without its body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BotProviderResponse {
    /// Whether the status is one of success.
    pub ok: bool,
    /// The status.
    pub status: u16,
}

/// Why a request to a provider has no answer.
#[derive(Clone, PartialEq, Eq)]
pub enum BotProviderRequestError {
    /// The caller's token fired. Never shown as a failure.
    Cancelled(CancelReason),
    /// The limit of time passed before the whole answer was there.
    TimedOut {
        /// The limit.
        timeout_ms: u64,
    },
    /// The address does not parse or holds a user name.
    InvalidAddress,
    /// A header cannot be sent.
    InvalidHeader,
    /// The answer is no JSON.
    InvalidJson {
        /// The length of the answer's body.
        bytes: usize,
    },
    /// No answer came.
    Failed {
        /// The code of the failure as node names it (`ECONNREFUSED`).
        code: &'static str,
    },
    /// The answer broke off.
    Terminated {
        /// The code of the failure as node names it.
        code: &'static str,
    },
}

impl fmt::Display for BotProviderRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled(_) => f.write_str("This operation was aborted"),
            Self::TimedOut { timeout_ms } => {
                write!(f, "Bot provider request timed out after {timeout_ms}ms.")
            }
            Self::InvalidAddress => f.write_str("the address of the request is not valid"),
            Self::InvalidHeader => f.write_str("a header of the request is not valid"),
            Self::InvalidJson { bytes } => {
                write!(f, "the answer of {bytes} bytes is not valid JSON")
            }
            Self::Failed { .. } => f.write_str("fetch failed"),
            Self::Terminated { .. } => f.write_str("terminated"),
        }
    }
}

impl fmt::Debug for BotProviderRequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BotProviderRequestError({self})")
    }
}

impl Error for BotProviderRequestError {}

/// Sends the request and hands the answer to `consume`. The limit of time and the token stay in
/// force while the body is read: a server that stalls after its headers would block the bot's queue
/// for ever otherwise.
fn run_bot_provider_request<T>(
    client: &Client,
    mut request: FetchRequest,
    timeout_ms: Option<u64>,
    cancel: &CancelToken,
    consume: impl FnOnce(FetchResponse) -> Result<T, ConsumeError>,
) -> Result<T, BotProviderRequestError> {
    let timeout_ms = timeout_ms.unwrap_or(BOT_PROVIDER_REQUEST_TIMEOUT_MS);
    let fails = |error: NetError, other: fn(&'static str) -> BotProviderRequestError| match error {
        NetError::Cancelled(reason) => BotProviderRequestError::Cancelled(reason),
        NetError::Timeout(Phase::Total) => BotProviderRequestError::TimedOut { timeout_ms },
        error => other(error.code()),
    };
    match Url::parse(&request.url) {
        Ok(url) if url.username().is_empty() && url.password().is_empty() => {}
        _ => return Err(BotProviderRequestError::InvalidAddress),
    }
    if request.headers.validate().is_err() {
        return Err(BotProviderRequestError::InvalidHeader);
    }
    request.timeout = Some(Duration::from_millis(timeout_ms));
    let response = fetch(client, request, cancel)
        .map_err(|error| fails(error, |code| BotProviderRequestError::Failed { code }))?;
    consume(response).map_err(|error| match error {
        ConsumeError::Net(error) => {
            fails(error, |code| BotProviderRequestError::Terminated { code })
        }
        ConsumeError::InvalidJson { bytes } => BotProviderRequestError::InvalidJson { bytes },
    })
}

/// What can go wrong while an answer is read.
enum ConsumeError {
    Net(NetError),
    InvalidJson { bytes: usize },
}

/// Sends a request to a provider and answers its status. No provider is trusted to end a request
/// that hangs: `timeout_ms` limits it, 15 seconds when there is none.
pub fn fetch_bot_provider(
    client: &Client,
    request: FetchRequest,
    timeout_ms: Option<u64>,
    cancel: &CancelToken,
) -> Result<BotProviderResponse, BotProviderRequestError> {
    run_bot_provider_request(client, request, timeout_ms, cancel, |response| {
        let answer = BotProviderResponse {
            ok: response.ok(),
            status: response.status,
        };
        // The caller needs the status alone, but the answer ends with its body.
        response.bytes().map_err(ConsumeError::Net)?;
        Ok(answer)
    })
}

/// Sends a request to a provider and answers its status and its payload.
pub fn fetch_bot_provider_json(
    client: &Client,
    request: FetchRequest,
    timeout_ms: Option<u64>,
    cancel: &CancelToken,
) -> Result<BotProviderJsonResponse, BotProviderRequestError> {
    run_bot_provider_request(client, request, timeout_ms, cancel, |response| {
        let (ok, status) = (response.ok(), response.status);
        let response_log_id = response.headers.get_combined("x-tt-logid");
        let body = response.bytes().map_err(ConsumeError::Net)?;
        let text = decode_text(&body);
        let payload = if text.is_empty() {
            None
        } else {
            match js_json_parse(&text) {
                Ok(payload) => Some(payload),
                Err(_) if ok => return Err(ConsumeError::InvalidJson { bytes: body.len() }),
                Err(_) => None,
            }
        };
        Ok(BotProviderJsonResponse {
            ok,
            status,
            payload,
            response_log_id,
        })
    })
}

/// A server on 127.0.0.1 that answers as the `script` of a row of lanes/t26/network_probe.out says.
#[cfg(test)]
pub(crate) mod scripted {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::Duration;

    use serde_json::{Value, json};

    pub(crate) const RECORD: &str = include_str!("../../../../../lanes/t26/network_probe.out");

    /// The rows of one kind; `count` is how many the record holds.
    pub(crate) fn rows(kind: &str, count: usize) -> Vec<Value> {
        let rows: Vec<Value> = RECORD
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("a row is JSON"))
            .filter(|row| row["kind"] == kind)
            .collect();
        assert_eq!(rows.len(), count, "rows of {kind}");
        rows
    }

    /// Runs `work` with the server's port and answers what it answers and the requests that came.
    /// An empty script is a port on which nothing listens.
    pub(crate) fn serve<T>(
        script: &Value,
        on_request: impl Fn() + Send + Sync,
        work: impl FnOnce(u16) -> T,
    ) -> (T, Vec<Value>) {
        let script = script.as_array().expect("a script");
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port of the system");
        let port = listener.local_addr().expect("the port").port();
        if script.is_empty() {
            drop(listener);
            return (work(port), Vec::new());
        }
        let done = AtomicBool::new(false);
        thread::scope(|scope| {
            let server = scope.spawn(|| {
                let mut seen = Vec::new();
                let mut waiting = Vec::new();
                for stream in listener.incoming() {
                    if done.load(Ordering::SeqCst) {
                        break;
                    }
                    let mut stream = stream.expect("a connection");
                    let Some(request) = read_request(&mut stream) else {
                        continue;
                    };
                    seen.push(request);
                    if let Some(stream) = answer(stream, script.get(seen.len() - 1)) {
                        waiting.push(stream);
                    }
                    on_request();
                }
                seen
            });
            // The server is woken when `work` panics too: the scope would wait for ever otherwise.
            struct Stop<'a>(&'a AtomicBool, u16);
            impl Drop for Stop<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::SeqCst);
                    drop(TcpStream::connect(("127.0.0.1", self.1)));
                }
            }
            let stop = Stop(&done, port);
            let answer = work(port);
            drop(stop);
            (answer, server.join().expect("the server ends"))
        })
    }

    fn is_kept(name: &str) -> bool {
        matches!(name, "authorization" | "content-type" | "anthropic-version")
            || name.starts_with("x-")
    }

    /// One request as a row tells it; none when the connection ends before it is whole.
    fn read_request(stream: &mut TcpStream) -> Option<Value> {
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .expect("a limit for a read");
        let mut input = Vec::new();
        let mut piece = [0u8; 4096];
        loop {
            if let Some(end) = input.windows(4).position(|it| it == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&input[..end]).into_owned();
                let mut lines = head.split("\r\n");
                let mut first = lines.next()?.split(' ');
                let headers: Vec<(String, String)> = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| (name.to_lowercase(), value.trim().to_owned()))
                    .collect();
                let length = headers
                    .iter()
                    .find(|(name, _)| name == "content-length")
                    .map_or(0, |(_, value)| value.parse().expect("a length"));
                let body = &input[end + 4..];
                if body.len() >= length {
                    // Two lines of one name mean one line with both values.
                    let mut kept: Vec<(String, String)> = Vec::new();
                    for (name, value) in headers {
                        if !is_kept(&name) {
                            continue;
                        }
                        match kept.iter_mut().find(|(other, _)| *other == name) {
                            Some((_, values)) => *values = format!("{values}, {value}"),
                            None => kept.push((name, value)),
                        }
                    }
                    kept.sort();
                    return Some(json!({
                        "method": first.next()?,
                        "target": first.next()?,
                        "headers": kept,
                        "body": String::from_utf8_lossy(body),
                    }));
                }
            }
            match stream.read(&mut piece) {
                Ok(count) if count > 0 => input.extend_from_slice(&piece[..count]),
                _ => return None,
            }
        }
    }

    /// Sends the answer; the connection comes back when it is to stay open.
    fn answer(mut stream: TcpStream, entry: Option<&Value>) -> Option<TcpStream> {
        let entry = entry?;
        let then = entry["then"].as_str();
        match then {
            Some("stall-head") => return Some(stream),
            Some("cut-head") => return None,
            _ => {}
        }
        let body = entry["body"].as_str().unwrap_or_default();
        let announced = body.len() + if then.is_some() { 5 } else { 0 };
        let mut text = format!(
            "HTTP/1.1 {} {}\r\n",
            entry["status"],
            entry["reason"].as_str().unwrap_or_default()
        );
        for header in entry["headers"].as_array().into_iter().flatten() {
            let part = |index: usize| header[index].as_str().expect("a header's part");
            text.push_str(&format!("{}: {}\r\n", part(0), part(1)));
        }
        text.push_str(&format!(
            "content-length: {announced}\r\nconnection: close\r\n\r\n{body}"
        ));
        // The client can be gone already: a cancelled request is.
        let sent = stream.write_all(text.as_bytes());
        (sent.is_ok() && then == Some("stall-body")).then_some(stream)
    }
}

#[cfg(test)]
mod tests {
    use zc_net::client::ClientOptions;
    use zc_net::fetch::FetchBody;

    use super::*;

    type Answer = (u16, bool, Option<Value>, Option<String>);

    /// Plays a row and answers what came back and what the server saw.
    fn play(row: &Value) -> (Result<Answer, BotProviderRequestError>, Vec<Value>) {
        let client = Client::new(ClientOptions::default());
        let cancel = CancelToken::new();
        if row["abort"] == "before" {
            cancel.cancel(CancelReason::User);
        }
        let on_request = || {
            if row["abort"] == "during" {
                cancel.cancel(CancelReason::User);
            }
        };
        scripted::serve(&row["script"], on_request, |port| {
            let url = row["url"].as_str().expect("an address");
            let init = &row["init"];
            let mut request = FetchRequest::new(
                init["method"].as_str().unwrap_or("GET"),
                &url.replace("PORT", &port.to_string()),
            );
            for (name, value) in init["headers"].as_object().into_iter().flatten() {
                request = request.header(name, value.as_str().expect("a header's value"));
            }
            request.body = init["body"]
                .as_str()
                .map(|text| FetchBody::Text(text.to_owned()));
            let limit = row["limitMs"].as_u64();
            if row["call"] == "json" {
                fetch_bot_provider_json(&client, request, limit, &cancel)
                    .map(|it| (it.status, it.ok, it.payload, it.response_log_id))
            } else {
                fetch_bot_provider(&client, request, limit, &cancel)
                    .map(|it| (it.status, it.ok, None, None))
            }
        })
    }

    /// The assertions name the row, never an address or a payload.
    #[test]
    fn an_answer_is_that_of_the_original() {
        let mut played = 0;
        for (index, row) in scripted::rows("provider", 72).iter().enumerate() {
            let expected = &row["answer"];
            if expected.is_null() {
                continue;
            }
            played += 1;
            let name = &row["name"];
            let (answer, seen) = play(row);
            let Ok((status, ok, payload, log_id)) = answer else {
                panic!("row {index}, {name}: no answer");
            };
            assert!(expected["status"] == status, "row {index}, {name}: status");
            assert!(expected["ok"] == ok, "row {index}, {name}: ok");
            let has_payload = row["hasPayload"] == true;
            assert!(
                payload == has_payload.then(|| expected["payload"].clone()),
                "row {index}, {name}: payload"
            );
            assert!(
                log_id.as_deref() == expected["responseLogId"].as_str(),
                "row {index}, {name}: log id"
            );
            assert!(
                row["seen"] == Value::from(seen),
                "row {index}, {name}: seen"
            );
        }
        assert_eq!(played, 47);
    }

    /// Every failure of the original is one here, and no text of one holds the bot's token.
    #[test]
    fn a_failure_is_that_of_the_original_without_its_secrets() {
        let mut played = 0;
        for (index, row) in scripted::rows("provider", 72).iter().enumerate() {
            let Some(message) = row["error"]["message"].as_str() else {
                continue;
            };
            played += 1;
            let name = &row["name"];
            let (answer, seen) = play(row);
            let Err(error) = answer else {
                panic!("row {index}, {name}: an answer");
            };
            let text = error.to_string();
            let is_equal = match message {
                "This operation was aborted" => {
                    error == BotProviderRequestError::Cancelled(CancelReason::User)
                }
                _ if row["error"]["name"] == "SyntaxError" => {
                    let bytes = row["script"][0]["body"].as_str().expect("a body").len();
                    error == BotProviderRequestError::InvalidJson { bytes }
                        && text == format!("the answer of {bytes} bytes is not valid JSON")
                }
                _ if message.starts_with("Headers.append") => {
                    error == BotProviderRequestError::InvalidHeader
                }
                _ if message.contains("URL") => error == BotProviderRequestError::InvalidAddress,
                _ => text == message,
            };
            assert!(is_equal, "row {index}, {name}: another failure");
            for text in [text, format!("{error:?}")] {
                for secret in ["INVENTED", "TOKEN", "pass"] {
                    assert!(!text.contains(secret), "row {index}, {name}: a leak");
                }
            }
            assert!(
                row["seen"] == Value::from(seen),
                "row {index}, {name}: seen"
            );
        }
        assert_eq!(played, 25);
    }
}
