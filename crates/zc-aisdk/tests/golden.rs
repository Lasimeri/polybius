//! The golden request: `ref/golden/req-001.json` is the body (and headers) that the real ZCodium
//! command line sent to a mock OpenAI-compatible provider for "Say ok." with its 17 tools. This
//! test rebuilds that call from equivalent input (the same messages and tools) through
//! `stream_text` and the OpenAI-compatible provider and compares the body text byte for byte.
//!
//! The golden body ends with five keys that ZCodium's model-option-map `fetch` wrapper appends
//! after the SDK built the body (`thinking`, `enable_thinking`, `reasoning_effort`, `reasoning`,
//! `max_completion_tokens`, after `stream_options`); they belong to the option-map lane and are
//! removed from the expectation (the test checks that they are exactly those trailing keys).
//! The headers of the golden file passed ZCodium's own header and security wrappers too; the test
//! checks the three this crate sees: `authorization`, `content-type` and `user-agent`, of which
//! only the caller's part is sent (the deviation in `src/http.rs`).

use std::sync::Arc;

use serde_json::{Map, Value};
use zc_aisdk::compat_provider::{OpenAICompatibleProviderSettings, create_openai_compatible};
use zc_aisdk::fetch::{Canned, CannedFetch, SharedFetch};
use zc_aisdk::prompt::{Content, ModelMessage};
use zc_aisdk::stream_text::{StreamTextOptions, TextStreamPart, stream_text};
use zc_aisdk::tools::{ToolSet, tool};
use zc_rt::CancelToken;

/// The keys the model-option-map wrapper appends after the SDK's body.
const OPTION_MAP_KEYS: [&str; 5] = [
    "thinking",
    "enable_thinking",
    "reasoning_effort",
    "reasoning",
    "max_completion_tokens",
];

const OK_STREAM: &str = concat!(
    "data: {\"id\":\"chatcmpl-mock\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",",
    "\"choices\":[{\"index\":0,\"delta\":{\"role\":\"assistant\",\"content\":\"\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-mock\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",",
    "\"choices\":[{\"index\":0,\"delta\":{\"content\":\"ok\"},\"finish_reason\":null}]}\n\n",
    "data: {\"id\":\"chatcmpl-mock\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",",
    "\"choices\":[{\"index\":0,\"delta\":{},\"finish_reason\":\"stop\"}]}\n\n",
    "data: {\"id\":\"chatcmpl-mock\",\"object\":\"chat.completion.chunk\",\"created\":1,\"model\":\"mock-model\",",
    "\"choices\":[],\"usage\":{\"prompt_tokens\":10,\"completion_tokens\":1,\"total_tokens\":11}}\n\n",
    "data: [DONE]\n\n"
);

/// The golden request of the reference tree beside the repository. A public clone has no such
/// tree: the test then skips with a note on stderr, except when `ZC_REF_REQUIRED` is set, where
/// a missing tree fails.
fn golden() -> Option<Value> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../ref/golden/req-001.json"
    );
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) => {
            assert!(
                std::env::var_os("ZC_REF_REQUIRED").is_none(),
                "ZC_REF_REQUIRED is set and the golden request is missing: {path}: {error}"
            );
            eprintln!("skipped: no reference tree ({path}: {error})");
            return None;
        }
    };
    Some(serde_json::from_str(&text).expect("the golden request is JSON"))
}

/// The SDK part of the golden body: everything up to `stream_options`.
fn sdk_body(body: &Map<String, Value>) -> Map<String, Value> {
    let keys: Vec<&String> = body.keys().collect();
    let end = keys
        .iter()
        .position(|k| *k == "stream_options")
        .expect("stream_options in the body")
        + 1;
    let trailing: Vec<&str> = keys[end..].iter().map(|k| k.as_str()).collect();
    assert_eq!(
        trailing, OPTION_MAP_KEYS,
        "the keys after stream_options are the option-map keys"
    );
    body.iter()
        .take(end)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn messages(body: &Map<String, Value>) -> Vec<ModelMessage> {
    body["messages"]
        .as_array()
        .expect("messages")
        .iter()
        .map(|m| {
            let content = m["content"].as_str().expect("string content").to_string();
            match m["role"].as_str() {
                Some("system") => ModelMessage::System {
                    content,
                    provider_options: None,
                },
                Some("user") => ModelMessage::User {
                    content: Content::Text(content),
                    provider_options: None,
                },
                other => panic!("unexpected role {other:?}"),
            }
        })
        .collect()
}

fn tools(body: &Map<String, Value>) -> ToolSet {
    body["tools"]
        .as_array()
        .expect("tools")
        .iter()
        .map(|t| {
            let function = &t["function"];
            let name = function["name"].as_str().expect("tool name").to_string();
            (
                name,
                tool(
                    function["description"].as_str(),
                    function["parameters"].clone(),
                ),
            )
        })
        .collect()
}

#[test]
fn the_golden_request_body_is_reproduced_byte_for_byte() {
    let Some(golden) = golden() else {
        return;
    };
    let body = golden["body"].as_object().expect("body object");
    let expected = sdk_body(body);
    let expected_text = zc_json::stringify::to_string(&Value::Object(expected));
    let tools = tools(body);
    assert_eq!(tools.len(), 17);

    let fetch = CannedFetch::new(vec![Canned::ok(
        &[("content-type", "text/event-stream")],
        OK_STREAM,
    )]);
    let shared: SharedFetch = fetch.clone();
    let provider = create_openai_compatible(OpenAICompatibleProviderSettings {
        base_url: "http://127.0.0.1:18555/v1".into(),
        name: "mock".into(),
        api_key: Some("rack-local-no-auth".into()),
        fetch: Some(shared),
        include_usage: Some(true),
        supports_structured_outputs: Some(false),
        ..Default::default()
    });
    let model = Arc::new(provider.chat_model(body["model"].as_str().expect("model id")));
    let mut options = StreamTextOptions::new(model, messages(body));
    options.allow_system_in_messages = Some(true);
    options.tools = Some(tools);
    options.max_retries = Some(0.0);
    options.headers = Some(vec![("User-Agent".into(), Some("ZCode/0.17.0".into()))]);
    let mut result = stream_text(options).expect("stream_text starts");
    let mut text = String::new();
    let cancel = CancelToken::new();
    while let Some(part) = result.next(&cancel).expect("the stream succeeds") {
        if let TextStreamPart::TextDelta { text: delta, .. } = part {
            text.push_str(&delta);
        }
    }
    assert_eq!(text, "ok");

    let requests = fetch.requests();
    assert_eq!(requests.len(), 1);
    let sent = &requests[0];
    assert_eq!(sent.url, "http://127.0.0.1:18555/v1/chat/completions");
    let sent_body = sent.body.as_deref().expect("a body");
    assert_eq!(sent_body.len(), expected_text.len(), "body length");
    assert!(
        sent_body == expected_text,
        "the body differs from the golden request"
    );
    let headers = golden["headers"].as_object().expect("headers");
    for name in ["authorization", "content-type"] {
        assert_eq!(sent.header(name), headers[name].as_str(), "{name}");
    }
    // The recorded agent is the caller's plus the SDK's own parts, which are not sent.
    assert_eq!(sent.header("user-agent"), Some("ZCode/0.17.0"));
    assert_eq!(
        headers["user-agent"].as_str(),
        Some("ZCode/0.17.0 ai-sdk/provider-utils/4.0.39 runtime/node.js/26")
    );
}
