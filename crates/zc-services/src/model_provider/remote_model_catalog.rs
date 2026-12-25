//! Port of `packages/services/src/model-provider/remoteModelCatalog.ts` (108 lines): "detect
//! available models", which asks a provider's list of models page by page. It reads only: neither a
//! success nor a failure writes a configuration.
//!
//! EVERY FAILURE'S TEXT GOES THROUGH THE ORIGINAL'S OWN REDACTION: the key, the header values and the
//! user name, the password, the query's values and the fragment of the draft's address stand in it
//! as `[REDACTED]`, plain, as JSON writes them and as an address does. The path of the address is
//! told, as by the original. The file has no type of its own that holds one of them.
//!
//! Differences:
//! - RECORDED DEVIATION: an answer that is no JSON (line 52, `response.json()`) is told as "the
//!   answer of N bytes is not valid JSON". The engine's text quotes a piece of the answer, and a cut
//!   piece of an echoed key escapes the redaction (row `body` with the answer `sk-invent`: a text
//!   that is a part of the key is told whole).
//! - `dependencies.fetch` is the client.
//! - The original has no signal of its caller. Here the executor takes a cancel token, and its firing
//!   is an `Err`, never a failure's text.
//! - A header value that is no text goes out as its JSON text; the original's type allows none.
//! - An answer above the network layer's limit for a body fails as one that breaks off.
//!
//! Proven by the 43 `catalog`, 26 `redact` and 6 `status` rows of lanes/t26/network_probe.out, which
//! hold the 7 executor cases of the original's remoteModelCatalog.test.ts (node 26.15.0; 24.14.0,
//! which the original pins, is not measured).

use std::borrow::Cow;
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value};
use zc_json::js_parse::js_json_parse;
use zc_json::number::is_js_whitespace;
use zc_json::stringify::quote;
use zc_net::client::Client;
use zc_net::error::{NetError, Phase};
use zc_net::fetch::{FetchRequest, decode_text, fetch};
use zc_net::headers::{Headers, is_valid_name};
use zc_net::url::{Url, encode_uri_component};
use zc_provider::model_listing::{
    False, RemoteModelCatalogRequest, RemoteModelCatalogResult, True,
    build_remote_model_list_request, parse_remote_model_list_page,
};
use zc_rt::{CancelReason, CancelToken};

/// The most pages that are asked for: a gateway that never ends its list is cut off here.
const MAX_PAGES: usize = 10;
/// The limit of time for each page.
const REQUEST_TIMEOUT: Duration = Duration::from_millis(15_000);

/// Asks a provider for its models. `Err` is the caller's own cancellation.
pub type RemoteModelCatalogExecutor = Box<
    dyn Fn(
            &RemoteModelCatalogRequest,
            &CancelToken,
        ) -> Result<RemoteModelCatalogResult, CancelReason>
        + Send
        + Sync,
>;

/// The executor over a client.
pub fn create_remote_model_catalog_executor(client: Arc<Client>) -> RemoteModelCatalogExecutor {
    Box::new(move |input, cancel| execute(&client, input, REQUEST_TIMEOUT, cancel))
}

/// Why there is no list.
enum Stop {
    Cancelled(CancelReason),
    /// A text that has not been redacted yet.
    Failed(String),
}

fn execute(
    client: &Client,
    input: &RemoteModelCatalogRequest,
    timeout: Duration,
    cancel: &CancelToken,
) -> Result<RemoteModelCatalogResult, CancelReason> {
    match list_models(client, input, timeout, cancel) {
        Ok(models) => Ok(RemoteModelCatalogResult::Success {
            success: True,
            models,
        }),
        Err(Stop::Failed(message)) => Ok(RemoteModelCatalogResult::Failure {
            success: False,
            message: redact_credentials(message, input),
        }),
        Err(Stop::Cancelled(reason)) => Err(reason),
    }
}

/// Every model of every page, each once, in the order of its first appearance.
fn list_models(
    client: &Client,
    input: &RemoteModelCatalogRequest,
    timeout: Duration,
    cancel: &CancelToken,
) -> Result<Vec<String>, Stop> {
    let mut request = build_remote_model_list_request(input).map_err(Stop::Failed)?;
    let mut models: Vec<String> = Vec::new();
    for _ in 0..MAX_PAGES {
        let mut call = FetchRequest::get(&request.url);
        let url = parse_url(&request.url)?;
        if !url.username().is_empty() || !url.password().is_empty() {
            return Err(Stop::Failed(format!(
                "Request cannot be constructed from a URL that includes credentials: {}",
                request.url
            )));
        }
        call.headers = request_headers(&request.headers).map_err(Stop::Failed)?;
        call.timeout = Some(timeout);
        let response = fetch(client, call, cancel).map_err(|error| stop(error, "fetch failed"))?;
        if !response.ok() {
            return Err(Stop::Failed(status_message(
                response.status,
                &response.status_text,
                &url,
            )));
        }
        let body = response
            .bytes()
            .map_err(|error| stop(error, "terminated"))?;
        let payload = js_json_parse(&decode_text(&body)).map_err(|_| {
            Stop::Failed(format!(
                "the answer of {} bytes is not valid JSON",
                body.len()
            ))
        })?;
        let page = parse_remote_model_list_page(&payload).map_err(Stop::Failed)?;
        for model_id in page.model_ids {
            if !models.contains(&model_id) {
                models.push(model_id);
            }
        }
        let Some(cursor) = page.cursor.filter(|cursor| !cursor.is_empty()) else {
            break;
        };
        request.url = with_cursor(url, cursor);
    }
    Ok(models)
}

fn parse_url(text: &str) -> Result<Url, Stop> {
    Url::parse(text).map_err(|_| Stop::Failed("Invalid URL".to_owned()))
}

/// The failure of a request; `other` is the engine's text for all but the end of the time.
fn stop(error: NetError, other: &str) -> Stop {
    match error {
        NetError::Cancelled(reason) => Stop::Cancelled(reason),
        NetError::Timeout(Phase::Total) => {
            Stop::Failed("The operation was aborted due to timeout".to_owned())
        }
        _ => Stop::Failed(other.to_owned()),
    }
}

/// `searchParams.set("after", cursor)`: the first `after` takes the value, every other one goes.
fn with_cursor(mut url: Url, cursor: String) -> String {
    let mut cursor = Some(cursor);
    let mut pairs = Vec::new();
    for (name, value) in url.query_pairs() {
        if name != "after" {
            pairs.push((name, value));
        } else if let Some(cursor) = cursor.take() {
            pairs.push((name, cursor));
        }
    }
    pairs.extend(cursor.map(|cursor| ("after".to_owned(), cursor)));
    url.set_query_pairs(&pairs);
    url.href()
}

/// The text of a status that is none of success. A 404 is most often a gateway whose list stands
/// below `/v1` while the base address lacks it, so its text names that.
///
/// The Chinese texts are those of the original's lines 40, 45 and 46.
fn status_message(status: u16, status_text: &str, url: &Url) -> String {
    let space = if status_text.is_empty() { "" } else { " " };
    // The address names the endpoint alone: no user name and no query.
    let endpoint = format!("{}{}", url.origin(), url.pathname());
    let hint = if status == 404 {
        "\u{ff1b}\u{82e5}\u{4e3a} OpenAI \u{517c}\u{5bb9}\u{7f51}\u{5173}\u{ff0c}\u{8bf7}\u{68c0}\
         \u{67e5} Base URL \u{662f}\u{5426}\u{9057}\u{6f0f} /v1 \u{524d}\u{7f00}"
    } else {
        ""
    };
    format!(
        "Provider \u{8fd4}\u{56de} {status}{space}{status_text}\
         \u{ff08}\u{8bf7}\u{6c42}\u{ff1a}GET {endpoint}{hint}\u{ff09}"
    )
}

fn header_text(value: &Value) -> Cow<'_, str> {
    match value {
        Value::String(text) => Cow::Borrowed(text),
        other => Cow::Owned(other.to_string()),
    }
}

/// The headers as `fetch` takes them, with its two refusals in its order: first every name and value
/// is asked for a character above U+00FF, then each header for its form.
fn request_headers(record: &Map<String, Value>) -> Result<Headers, String> {
    for (name, value) in record {
        for text in [name.as_str(), &header_text(value)] {
            if let Some((index, unit)) = text.encode_utf16().enumerate().find(|it| it.1 > 255) {
                return Err(format!(
                    "Cannot convert argument to a ByteString because the character at index \
                     {index} has a value of {unit} which is greater than 255."
                ));
            }
        }
    }
    let mut headers = Headers::new();
    for (name, value) in record {
        let value = header_text(value);
        let value = value.trim_matches(['\t', '\n', '\r', ' ']);
        if !is_valid_name(name) {
            return Err(format!(
                "Headers.append: \"{name}\" is an invalid header name."
            ));
        }
        if value.contains(['\0', '\n', '\r']) {
            return Err(format!(
                "Headers.append: \"{value}\" is an invalid header value."
            ));
        }
        headers.append(name.as_str(), value);
    }
    Ok(headers)
}

/// `value.replace(/^(?:Bearer|Basic)\s+/iu, "")`. By the flags `iu` a long s (U+017F) is an s.
fn without_scheme(value: &str) -> &str {
    for scheme in ["bearer", "basic"] {
        let mut rest = value.chars();
        let is_scheme = scheme.chars().all(|expected| {
            rest.next().is_some_and(|it| {
                it.to_ascii_lowercase() == expected || (it, expected) == ('\u{17f}', 's')
            })
        });
        let rest = rest.as_str();
        if is_scheme && rest.starts_with(is_js_whitespace) {
            return rest.trim_start_matches(is_js_whitespace);
        }
    }
    value
}

/// Takes the draft's credentials out of a text. `fetch` quotes a header's value in its refusal, so
/// the key alone is not enough; each is looked for as it is, trimmed, as JSON writes it and as an
/// address does, the longest first.
fn redact_credentials(mut message: String, input: &RemoteModelCatalogRequest) -> String {
    let header_values: Vec<Cow<'_, str>> = input
        .headers
        .iter()
        .flat_map(Map::values)
        .map(header_text)
        .collect();
    let mut secrets: Vec<String> = vec![input.api_key.clone().unwrap_or_default()];
    secrets.extend(header_values.iter().map(|value| value.to_string()));
    secrets.extend(
        header_values
            .iter()
            .map(|value| without_scheme(value).to_owned()),
    );
    // An address that does not parse has no parts; the key and the headers are still taken out.
    if let Ok(url) = Url::parse(&input.base_url) {
        secrets.push(url.username().to_owned());
        secrets.push(url.password().to_owned());
        secrets.extend(url.query_pairs().into_iter().map(|(_, value)| value));
        secrets.extend(url.hash().strip_prefix('#').map(str::to_owned));
    }
    let mut variants: Vec<String> = Vec::new();
    for secret in &secrets {
        for value in [secret, secret.trim_matches(is_js_whitespace)] {
            if value.is_empty() {
                continue;
            }
            let quoted = quote(value);
            for variant in [
                value.to_owned(),
                quoted[1..quoted.len() - 1].to_owned(),
                encode_uri_component(value),
            ] {
                if !variants.contains(&variant) {
                    variants.push(variant);
                }
            }
        }
    }
    variants.sort_by_key(|variant| std::cmp::Reverse(variant.encode_utf16().count()));
    for variant in &variants {
        message = message.replace(variant.as_str(), "[REDACTED]");
    }
    message
}

#[cfg(test)]
mod tests {
    use zc_net::client::ClientOptions;

    use super::*;
    use crate::bots::providers::provider_request::scripted;

    fn input(row: &Value, port: u16) -> RemoteModelCatalogRequest {
        let mut input: RemoteModelCatalogRequest =
            serde_json::from_value(row["input"].clone()).expect("a draft");
        input.base_url = input.base_url.replace("PORT", &port.to_string());
        input
    }

    fn message_of(result: RemoteModelCatalogResult) -> Option<String> {
        match result {
            RemoteModelCatalogResult::Failure { message, .. } => Some(message),
            RemoteModelCatalogResult::Success { .. } => None,
        }
    }

    /// The assertions name the row, never a text of it.
    #[test]
    fn a_list_is_that_of_the_original() {
        let client = Client::new(ClientOptions::default());
        for (index, row) in scripted::rows("catalog", 43).iter().enumerate() {
            let name = &row["name"];
            let timeout = row["limitMs"]
                .as_u64()
                .map_or(REQUEST_TIMEOUT, Duration::from_millis);
            let (result, seen) = scripted::serve(
                &row["script"],
                || {},
                |port| {
                    let result = execute(&client, &input(row, port), timeout, &CancelToken::new());
                    let text = serde_json::to_string(&result.expect("nobody cancels"))
                        .expect("a result is JSON");
                    text.replace(&format!("127.0.0.1:{port}"), "127.0.0.1:PORT")
                },
            );
            let mut expected = row["answer"].clone();
            // The recorded deviation: the length of the answer instead of the engine's text.
            let is_empty_answer = row["script"][0]["status"] == 204;
            if let Some(bytes) = row["notJsonBytes"]
                .as_u64()
                .or(is_empty_answer.then_some(0))
            {
                expected["message"] =
                    format!("the answer of {bytes} bytes is not valid JSON").into();
            }
            let result: Value = serde_json::from_str(&result).expect("a result is JSON");
            assert!(result == expected, "row {index}, {name}: another result");
            assert!(
                row["seen"] == Value::from(seen),
                "row {index}, {name}: seen"
            );
        }
    }

    #[test]
    fn a_text_is_redacted_as_by_the_original() {
        for (index, row) in scripted::rows("redact", 26).iter().enumerate() {
            let message = row["message"].as_str().expect("a message").to_owned();
            assert!(
                redact_credentials(message, &input(row, 0)) == row["answer"]["message"],
                "row {index}: another text"
            );
        }
    }

    #[test]
    fn a_status_is_told_as_by_the_original() {
        for (index, row) in scripted::rows("status", 6).iter().enumerate() {
            let input = input(row, 0);
            let request = build_remote_model_list_request(&input).expect("a request");
            let status = row["status"].as_u64().and_then(|it| u16::try_from(it).ok());
            let message = status_message(
                status.expect("a status"),
                row["reason"].as_str().expect("a reason"),
                &Url::parse(&request.url).expect("an address"),
            );
            assert!(
                redact_credentials(message, &input) == row["answer"]["message"],
                "row {index}: another text"
            );
        }
    }

    /// The port's own: a cancellation stays one, before the request and while its answer is awaited.
    #[test]
    fn a_cancellation_is_no_failure() {
        let script = serde_json::json!([{ "status": 200, "then": "stall-head" }]);
        let row = &scripted::rows("catalog", 43)[0];
        for is_early in [true, false] {
            let cancel = CancelToken::new();
            if is_early {
                cancel.cancel(CancelReason::User);
            }
            let executor = create_remote_model_catalog_executor(Arc::new(Client::new(
                ClientOptions::default(),
            )));
            let (result, seen) = scripted::serve(
                &script,
                || {
                    cancel.cancel(CancelReason::User);
                },
                |port| executor(&input(row, port), &cancel).map(message_of),
            );
            assert!(result == Err(CancelReason::User), "early: {is_early}");
            assert_eq!(seen.len(), usize::from(!is_early));
        }
    }
}
