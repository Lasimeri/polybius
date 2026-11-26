//! End-to-end tests of the OpenAI-compatible chat provider over real sockets: the default
//! `NetFetch` (the `zc_net` client) against a loopback `zc_net::server` acting as the provider.
//! They cover what the replayed differential cases in `tests/stream_text.rs` cannot: chunked
//! HTTP framing, a server-sent event stream arriving in pieces, cancellation of a blocked socket
//! read, retries across connections, and a refused connection.

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::error::AiError;
use zc_aisdk::generate_text::{GenerateTextOptions, generate_text};
use zc_aisdk::prompt::{Content, ModelMessage};
use zc_aisdk::stream_text::{StreamTextOptions, TextStreamPart, stream_text};
use zc_net::server::{IncomingRequest, ResponseWriter, Server};
use zc_rt::registry::{self, Handle};
use zc_rt::{CancelReason, CancelToken};

/// One SSE chunk of a chat completion stream.
fn chunk(delta: &str, finish: Option<&str>) -> String {
    let finish = finish.map_or("null".to_string(), |f| format!("\"{f}\""));
    format!(
        "data: {{\"id\":\"c1\",\"created\":1700000000,\"model\":\"m\",\"choices\":[{{\"index\":0,\"delta\":{delta},\"finish_reason\":{finish}}}]}}\n\n"
    )
}

/// A provider on 127.0.0.1 that records request bodies and answers with `respond`.
struct MockProvider {
    url: String,
    bodies: Arc<Mutex<Vec<String>>>,
    stop: CancelToken,
    thread: Option<Handle<()>>,
}

impl MockProvider {
    fn start<F>(respond: F) -> MockProvider
    where
        F: Fn(usize, &CancelToken, &mut ResponseWriter<'_>) -> zc_net::error::NetResult<()>
            + Send
            + Sync
            + 'static,
    {
        let server = Server::bind("127.0.0.1:0").expect("bind a loopback port");
        let url = format!("http://{}/v1", server.local_addr());
        let bodies = Arc::new(Mutex::new(Vec::new()));
        let stop = CancelToken::new();
        let recorded = bodies.clone();
        let token = stop.clone();
        let handler = move |request: &mut IncomingRequest<'_>,
                            response: &mut ResponseWriter<'_>| {
            assert_eq!(request.path(), "/v1/chat/completions");
            let body = request.read_body_text()?;
            let index = {
                let mut list = recorded.lock().unwrap_or_else(|p| p.into_inner());
                list.push(body);
                list.len() - 1
            };
            respond(index, request.cancel(), response)
        };
        let thread = registry::spawn("zc-aisdk-test-provider", move || {
            let _ = server.serve(handler, &token);
        });
        MockProvider {
            url,
            bodies,
            stop,
            thread: Some(thread),
        }
    }

    fn bodies(&self) -> Vec<String> {
        self.bodies
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }
}

impl Drop for MockProvider {
    fn drop(&mut self) {
        self.stop.cancel(CancelReason::Shutdown);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn hi() -> Vec<ModelMessage> {
    vec![ModelMessage::User {
        content: Content::Text("Hi".into()),
        provider_options: None,
    }]
}

fn model(url: &str) -> Arc<zc_aisdk::compat_chat::OpenAICompatibleChatLanguageModel> {
    Arc::new(
        create_openai_compatible(OpenAICompatibleProviderSettings {
            base_url: url.into(),
            name: "local".into(),
            api_key: Some("k".into()),
            include_usage: Some(true),
            ..Default::default()
        })
        .chat_model("m"),
    )
}

fn sse_response(
    response: &mut ResponseWriter<'_>,
    pieces: &[&str],
) -> zc_net::error::NetResult<()> {
    response.status(200);
    response.start_sse()?;
    for piece in pieces {
        response.write_chunk(piece.as_bytes())?;
    }
    response.finish()
}

#[test]
fn streams_text_over_a_real_socket() {
    let first = chunk("{\"role\":\"assistant\",\"content\":\"Hel\"}", None);
    let second = chunk("{\"content\":\"lo\"}", Some("stop"));
    let provider = MockProvider::start(move |_, _, response| {
        let all = format!("{first}{second}data: [DONE]\n\n");
        let (a, b) = all.split_at(17);
        let (b, c) = b.split_at(40);
        sse_response(response, &[a, b, c])
    });
    let mut result =
        stream_text(StreamTextOptions::new(model(&provider.url), hi())).expect("starts");
    let cancel = CancelToken::new();
    let mut text = String::new();
    let mut kinds = Vec::new();
    while let Some(part) = result.next(&cancel).expect("the stream succeeds") {
        kinds.push(part.kind());
        if let TextStreamPart::TextDelta { text: delta, .. } = &part {
            text.push_str(delta);
        }
    }
    assert_eq!(text, "Hello");
    assert_eq!(
        kinds,
        [
            "start",
            "start-step",
            "text-start",
            "text-delta",
            "text-delta",
            "text-end",
            "finish-step",
            "finish"
        ]
    );
    assert_eq!(
        provider.bodies(),
        vec![
            r#"{"model":"m","messages":[{"role":"user","content":"Hi"}],"stream":true,"stream_options":{"include_usage":true}}"#
        ]
    );
    let outcome = result.outcome().expect("ended");
    assert!(matches!(outcome.text().result(), Some(Ok(text)) if text == "Hello"));
}

#[test]
fn abort_stops_a_blocked_read_promptly() {
    let first = chunk("{\"content\":\"partial\"}", None);
    let provider = MockProvider::start(move |_, server_cancel, response| {
        response.status(200);
        response.start_sse()?;
        response.write_chunk(first.as_bytes())?;
        server_cancel.wait(Duration::from_secs(10));
        response.finish()
    });
    let mut options = StreamTextOptions::new(model(&provider.url), hi());
    let abort = options.abort.clone();
    options.max_retries = Some(0.0);
    let mut result = stream_text(options).expect("starts");
    let cancel = CancelToken::new();
    let mut aborted_at = None;
    let mut last = None;
    while let Some(part) = result.next(&cancel).expect("an abort is not a failure") {
        if matches!(part, TextStreamPart::TextDelta { .. }) && aborted_at.is_none() {
            aborted_at = Some(Instant::now());
            abort.cancel(CancelReason::User);
        }
        last = Some(part);
    }
    let elapsed = aborted_at.expect("a text delta arrived").elapsed();
    assert!(
        elapsed < Duration::from_millis(500),
        "the abort took {elapsed:?}"
    );
    assert!(
        matches!(last, Some(TextStreamPart::Abort { reason: Some(ref r) }) if r == "cancelled by the user")
    );
    let outcome = result.outcome().expect("ended");
    assert!(matches!(
        outcome.text().result(),
        Some(Err(AiError::Cancelled(CancelReason::User)))
    ));
}

#[test]
fn retries_a_429_across_connections() {
    let ok = format!(
        "{}data: [DONE]\n\n",
        chunk("{\"content\":\"ok\"}", Some("stop"))
    );
    let provider = MockProvider::start(move |index, _, response| {
        if index == 0 {
            response.status(429);
            response.header("retry-after", "0");
            response.header("content-type", "application/json");
            return response.send_text("{\"error\":{\"message\":\"slow down\"}}");
        }
        sse_response(response, &[&ok])
    });
    let mut result =
        stream_text(StreamTextOptions::new(model(&provider.url), hi())).expect("starts");
    let cancel = CancelToken::new();
    let mut text = String::new();
    while let Some(part) = result.next(&cancel).expect("the retry succeeds") {
        if let TextStreamPart::TextDelta { text: delta, .. } = &part {
            text.push_str(delta);
        }
    }
    assert_eq!(text, "ok");
    assert_eq!(provider.bodies().len(), 2);
}

#[test]
fn generate_text_over_a_real_socket_and_http_errors() {
    let provider = MockProvider::start(|index, _, response| {
        response.header("content-type", "application/json");
        if index == 0 {
            return response.send_text(
                "{\"id\":\"g1\",\"created\":1,\"model\":\"m\",\"choices\":[{\"message\":{\"content\":\"done\"},\"finish_reason\":\"stop\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1}}",
            );
        }
        response.status(400);
        response.send_text("{\"error\":{\"message\":\"bad request\",\"code\":\"x\"}}")
    });
    let result =
        generate_text(GenerateTextOptions::new(model(&provider.url), hi())).expect("generates");
    assert_eq!(result.text(), "done");
    assert_eq!(result.total_usage.total_tokens, Some(4));
    assert_eq!(result.output().ok().and_then(|v| v.as_str()), Some("done"));

    let mut options = GenerateTextOptions::new(model(&provider.url), hi());
    options.max_retries = Some(0.0);
    match generate_text(options) {
        Err(AiError::ApiCall(error)) => {
            assert_eq!(error.status_code, Some(400));
            assert_eq!(error.message, "bad request");
            assert!(!error.is_retryable);
            assert_eq!(error.url, format!("{}/chat/completions", provider.url));
        }
        other => panic!("expected an APICallError, got {other:?}"),
    }
}

#[test]
fn a_refused_connection_is_a_retryable_api_call_error() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        listener.local_addr().expect("address").port()
    };
    let mut options = StreamTextOptions::new(model(&format!("http://127.0.0.1:{port}/v1")), hi());
    options.max_retries = Some(0.0);
    let mut result = stream_text(options).expect("starts");
    let cancel = CancelToken::new();
    let mut error = None;
    while let Some(part) = result.next(&cancel).expect("the failure is an error part") {
        if let TextStreamPart::Error { error: e } = part {
            error = Some(e);
        }
    }
    match error {
        Some(AiError::ApiCall(api)) => {
            assert!(api.is_retryable);
            assert!(
                api.message.starts_with("Cannot connect to API: "),
                "{}",
                api.message
            );
            assert_eq!(api.status_code, None);
        }
        other => panic!("expected an APICallError part, got {other:?}"),
    }
}
