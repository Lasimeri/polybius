//! Port of `packages/services/src/providers/api/apiJson.ts` (92 lines).
//!
//! Sends a request through an [`ApiClient`] and reads the answer as JSON; whatever is wrong with
//! the answer becomes an [`ApiError`] with the status and the ids that help to trace it.
//!
//! Differences:
//! - The original casts the parsed value to the caller's type without a check. [`read_api_json`]
//!   returns the value, and the caller reads its own type from it.
//! - RECORDED DEVIATION: a cancellation while the body is read stays
//!   [`SharedError::Cancelled`], which this port never shows as a failure. The original wraps the
//!   abort in an `ApiError`, or answers `HTTP <status>` when the status was an error (read, not
//!   probed).
//! - When the connection breaks inside a body of status 2xx, the message is the text of this
//!   port's network layer; node's is `terminated`.
//!
//! Proven by the `api` rows of lanes/t26/group_one_probe.out (node 26.15.0; 24.14.0, which the
//! original pins, is not measured), the texts of a failed JSON parse included.

use serde_json::Value;
use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_net::error::NetError;
use zc_net::fetch::FetchResponse;
use zc_net::headers::Headers;
use zc_rt::{CancelReason, CancelToken};
use zc_shared::api::{ApiClient, ApiError, ApiErrorOptions, ApiRequestInit};
use zc_shared::errors::SharedError;

const DIAGNOSTIC_RESPONSE_HEADER_NAMES: [&str; 3] = ["x-request-id", "x-trace-id", "x-span-id"];

fn resolve_method(init: &ApiRequestInit) -> String {
    init.method.as_deref().unwrap_or("GET").to_uppercase()
}

fn read_diagnostic_response_headers(headers: &Headers) -> Option<Vec<(String, String)>> {
    let found: Vec<(String, String)> = DIAGNOSTIC_RESPONSE_HEADER_NAMES
        .iter()
        .filter_map(|name| {
            let value = headers.get(name)?.trim_matches(is_js_whitespace);
            (!value.is_empty()).then(|| ((*name).to_owned(), value.to_owned()))
        })
        .collect();
    (!found.is_empty()).then_some(found)
}

/// What an answer with an error status says: the text under `error`, `message`, `msg` or `detail`
/// of a JSON body, else the body itself, else the status.
fn read_response_message(response: FetchResponse) -> Result<String, CancelReason> {
    let status = format!("HTTP {}", response.status);
    let body = match response.text() {
        Ok(body) => body,
        Err(NetError::Cancelled(reason)) => return Err(reason),
        Err(_) => return Ok(status),
    };
    let trimmed = body.trim_matches(is_js_whitespace);
    if trimmed.is_empty() {
        return Ok(status);
    }
    let parsed = match js_json_parse(trimmed) {
        // Reading a property of `null` throws, which the original catches like a failed parse.
        Err(_) | Ok(Value::Null) => return Ok(trimmed.to_owned()),
        Ok(parsed) => parsed,
    };
    let message = ["error", "message", "msg", "detail"]
        .iter()
        .find_map(|key| parsed.get(key)?.as_str())
        .unwrap_or_default()
        .trim_matches(is_js_whitespace);
    Ok(if message.is_empty() {
        status
    } else {
        message.to_owned()
    })
}

/// Sends a request and returns the JSON value of its answer.
///
/// Fails with the client's own error when no answer came, and with an [`ApiError`] for a status
/// outside 2xx and for a body that is not JSON.
pub fn read_api_json(
    api_client: &dyn ApiClient,
    input: &str,
    init: ApiRequestInit,
    cancel: &CancelToken,
) -> Result<Value, SharedError> {
    let method = resolve_method(&init);
    let response = api_client.request(input, init, cancel)?;
    let status = response.status;
    let response_headers = read_diagnostic_response_headers(&response.headers);
    let failure = |message: String, cause: Option<String>| {
        SharedError::from(ApiError::new(ApiErrorOptions {
            message,
            url: input.to_owned(),
            method: Some(method),
            status: Some(status),
            response_headers,
            cause,
        }))
    };
    if !response.ok() {
        return Err(failure(read_response_message(response)?, None));
    }
    match response.text() {
        Ok(body) => js_json_parse(&body).map_err(|message| {
            let cause = format!("SyntaxError: {message}");
            failure(message, Some(cause))
        }),
        Err(NetError::Cancelled(reason)) => Err(SharedError::Cancelled(reason)),
        Err(error) => Err(failure(error.to_string(), Some(error.to_string()))),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use zc_net::client::{Client, ClientOptions};
    use zc_net::fetch::{FetchRequest, fetch};
    use zc_net::server::{IncomingRequest, ResponseWriter, Server};

    use super::*;

    const RECORD: &str = include_str!("../../../../../lanes/t26/group_one_probe.out");
    const URL: &str = "https://example.com/client/configs";
    /// The limit of every wait here.
    const LIMIT_MS: u64 = 20_000;

    fn rows(kind: &str) -> Vec<Value> {
        RECORD
            .lines()
            .map(|line| serde_json::from_str(line).expect("a row is JSON"))
            .filter(|row: &Value| row["kind"] == kind)
            .collect()
    }

    /// Answers every request with the page `path` of the local server, whatever URL it names, and
    /// keeps what it was asked.
    struct LocalPage {
        base: String,
        path: String,
        asked: Mutex<Vec<(String, Option<String>)>>,
        cancel_after_head: bool,
    }

    impl ApiClient for LocalPage {
        fn request(
            &self,
            input: &str,
            init: ApiRequestInit,
            cancel: &CancelToken,
        ) -> Result<FetchResponse, SharedError> {
            self.asked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push((input.to_owned(), init.method));
            let mut request = FetchRequest::get(&format!("{}{}", self.base, self.path));
            request.timeout = Some(std::time::Duration::from_millis(LIMIT_MS));
            let client = Client::new(ClientOptions::default());
            let response = fetch(&client, request, cancel)
                .map_err(|error| SharedError::message(error.to_string()))?;
            if self.cancel_after_head {
                cancel.cancel(CancelReason::User);
            }
            Ok(response)
        }
    }

    /// Runs `run` against a server on 127.0.0.1 that answers `/<n>` with row n of the record, and
    /// `/breaks/<status>` with a body that ends too early.
    fn with_server(run: impl FnOnce(&dyn Fn(&str) -> LocalPage)) {
        let server = Server::bind(("127.0.0.1", 0)).expect("a local port binds");
        let base = format!("http://{}", server.local_addr());
        let stop = CancelToken::new();
        let server_stop = stop.clone();
        let table = Arc::new(rows("api"));
        let thread = zc_rt::registry::spawn("t26-api-json-server", move || {
            let handler = move |request: &mut IncomingRequest<'_>,
                                response: &mut ResponseWriter<'_>| {
                let path = request.path().trim_start_matches('/').to_owned();
                if let Some(status) = path.strip_prefix("breaks/") {
                    response.status(status.parse().expect("a status"));
                    response.start_stream()?;
                    response.write_chunk(b"{\"a\":")?;
                    return Err(NetError::Protocol("cut off for the test".to_owned()));
                }
                let row = &table[path.parse::<usize>().expect("a row number")];
                response.status(row["status"].as_u64().expect("a status") as u16);
                for header in row["headers"].as_array().expect("headers") {
                    response.header(
                        header[0].as_str().expect("a name"),
                        header[1].as_str().expect("a value"),
                    );
                }
                response.send(row["body"].as_str().unwrap_or_default())
            };
            server.serve(handler, &server_stop)
        });
        run(&|path| LocalPage {
            base: base.clone(),
            path: path.to_owned(),
            asked: Mutex::default(),
            cancel_after_head: false,
        });
        stop.cancel(CancelReason::Shutdown);
        assert!(thread.join().is_ok(), "the server thread ended");
    }

    fn init(method: &Value) -> ApiRequestInit {
        ApiRequestInit {
            method: method.as_str().map(str::to_owned),
            ..ApiRequestInit::default()
        }
    }

    #[test]
    fn every_row_of_the_original_is_answered() {
        with_server(|page| {
            let mut wrong = Vec::new();
            let table = rows("api");
            assert_eq!(table.len(), 34);
            for (index, row) in table.iter().enumerate() {
                let client = page(&format!("/{index}"));
                let answer = read_api_json(&client, URL, init(&row["method"]), &CancelToken::new());
                let answer = match answer {
                    Ok(value) => serde_json::json!({ "value": value }),
                    Err(SharedError::Api(error)) => {
                        let headers = error.response_headers.map(|headers| {
                            Value::Object(
                                headers
                                    .into_iter()
                                    .map(|(name, value)| (name, Value::String(value)))
                                    .collect(),
                            )
                        });
                        serde_json::json!({ "error": {
                            "name": ApiError::NAME,
                            "message": error.message,
                            "url": error.url,
                            "method": error.method,
                            "status": error.status,
                            "responseHeaders": headers,
                            "cause": error.cause,
                        }})
                    }
                    Err(other) => serde_json::json!({ "other": other.to_string() }),
                };
                for key in ["value", "error", "other"] {
                    if answer.get(key) != row.get(key) {
                        wrong.push(format!("{}: {answer}", row["name"]));
                    }
                }
                let asked = client.asked.into_inner().expect("no thread panicked");
                assert_eq!(serde_json::json!(asked), row["requests"]);
            }
            assert!(wrong.is_empty(), "{} wrong: {wrong:#?}", wrong.len());
        });
    }

    #[test]
    fn a_body_that_breaks_off_is_an_api_error() {
        with_server(|page| {
            for row in rows("api-body-breaks") {
                let status = &row["status"];
                let client = page(&format!("/breaks/{status}"));
                let answer = read_api_json(&client, URL, init(&Value::Null), &CancelToken::new());
                let Err(SharedError::Api(error)) = answer else {
                    panic!("{status}: no ApiError but {answer:?}");
                };
                assert_eq!(serde_json::json!(error.status), *status);
                if status == 500 {
                    assert_eq!(row["message"], error.message);
                } else {
                    assert_eq!(error.cause.as_ref(), Some(&error.message));
                }
            }
        });
    }

    #[test]
    fn the_error_of_the_client_passes_unchanged() {
        struct NoWayOut;
        impl ApiClient for NoWayOut {
            fn request(
                &self,
                _input: &str,
                _init: ApiRequestInit,
                _cancel: &CancelToken,
            ) -> Result<FetchResponse, SharedError> {
                Err(SharedError::message("no way out"))
            }
        }
        assert_eq!(rows("api-client-throws")[0]["same"], true);
        let answer = read_api_json(&NoWayOut, URL, init(&Value::Null), &CancelToken::new());
        assert_eq!(answer, Err(SharedError::message("no way out")));
    }

    #[test]
    fn a_cancellation_while_the_body_is_read_stays_a_cancellation() {
        with_server(|page| {
            for status in [200, 500] {
                let mut client = page(&format!("/breaks/{status}"));
                client.cancel_after_head = true;
                let answer = read_api_json(&client, URL, init(&Value::Null), &CancelToken::new());
                assert_eq!(answer, Err(SharedError::Cancelled(CancelReason::User)));
            }
        });
    }
}
