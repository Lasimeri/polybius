//! Port of `apps/zcode-cli/packages/adapters/src/model/model-option-map-fetch.ts` (53 lines): a
//! fetch wrapper that patches the request body with the model option maps.
//!
//! Differences from the TypeScript: a request is always a `zc_aisdk::fetch::FetchRequest` with
//! a text body or none (the `Request` object form does not exist), so the non-text body branch
//! has no Rust form. The capture is shared (`Arc<Mutex<..>>`): the TypeScript object is
//! written by the fetch and read by the runner. `JSON.parse`'s SyntaxError is the record
//! `{ name: "SyntaxError", message }` with JavaScriptCore's text for the failure states pinned
//! by `lanes/t15/claims_probe.ts`; other states keep serde's message (see
//! `json_parse_error_message`).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{Fetch, FetchRequest, FetchResponse, SharedFetch};
use zc_option_map::option_maps::{CompiledModelOptionMaps, ModelOptionValues};
use zc_rt::CancelToken;

use super::model_execution::ThrownErrorRecord;

/// The JSON object type of the option maps (`JsonObject`).
pub type JsonObject = serde_json::Map<String, Value>;

/// `RawRequestBodyCapture`: the last patched body.
#[derive(Debug, Clone, Default)]
pub struct RawRequestBodyCapture {
    body: Arc<Mutex<Option<JsonObject>>>,
}

impl RawRequestBodyCapture {
    /// `capture.body`.
    pub fn body(&self) -> Option<JsonObject> {
        self.body.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, body: JsonObject) {
        *self.body.lock().unwrap_or_else(|p| p.into_inner()) = Some(body);
    }
}

/// The input of [`create_model_option_map_fetch`].
#[derive(Clone)]
pub struct CreateModelOptionMapFetchInput {
    /// `capture`.
    pub capture: Option<RawRequestBodyCapture>,
    /// `fetch`.
    pub fetch: SharedFetch,
    /// `maps`.
    pub maps: CompiledModelOptionMaps,
    /// `values`.
    pub values: ModelOptionValues,
}

struct ModelOptionMapFetch {
    input: CreateModelOptionMapFetchInput,
}

impl Fetch for ModelOptionMapFetch {
    fn fetch(
        &self,
        mut request: FetchRequest,
        cancel: &CancelToken,
    ) -> Result<FetchResponse, AiError> {
        let Some(body_text) = request.body.clone() else {
            return self.input.fetch.fetch(request, cancel);
        };
        let body = parse_json_object(&body_text)?;
        let patched = self
            .input
            .maps
            .apply(&body, &self.input.values)
            .map_err(|error| AiError::Message(error.to_string()))?;
        if let Some(capture) = &self.input.capture {
            capture.set(patched.clone());
        }
        request.body = Some(zc_json::stringify::to_string(&Value::Object(patched)));
        self.input.fetch.fetch(request, cancel)
    }
}

/// `createModelOptionMapFetch`.
pub fn create_model_option_map_fetch(input: CreateModelOptionMapFetchInput) -> SharedFetch {
    Arc::new(ModelOptionMapFetch { input })
}

fn parse_json_object(body: &str) -> Result<JsonObject, AiError> {
    match serde_json::from_str::<Value>(body) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(AiError::Message(
            "Model option maps require a JSON object request body.".into(),
        )),
        // `JSON.parse` throws its SyntaxError (the record `{ name: "SyntaxError", message }`).
        Err(error) => Err(AiError::custom(ThrownErrorRecord(json!({
            "name": "SyntaxError",
            "message": json_parse_error_message(body)
                .unwrap_or_else(|| error.to_string()),
        })))),
    }
}

/// The message of the runtime's `JSON.parse` SyntaxError for `text` (JavaScriptCore, the
/// runtime the original runs on), for the failure states pinned by `lanes/t15/claims_probe.ts`:
/// end of input where a value is expected (`""`, `{"a":`), end of input inside an object before
/// a key (`{`) or inside an array after a value (`[1`), an identifier that is not a literal
/// (`nul`) and a missing `:` after a key (`{"a" 1}`). Any other failure state is `None` (the
/// caller keeps serde's message: not pinned).
fn json_parse_error_message(text: &str) -> Option<String> {
    let mut parser = JscJsonProbe {
        bytes: text.as_bytes(),
        position: 0,
    };
    match parser.value() {
        Err(Some(message)) => Some(format!("JSON Parse error: {message}")),
        Err(None) | Ok(()) => None,
    }
}

/// A JSON reader that stops at the first error and names it as JavaScriptCore does for the
/// pinned states (`Err(None)` is an unpinned state).
struct JscJsonProbe<'a> {
    bytes: &'a [u8],
    position: usize,
}

type ProbeResult = Result<(), Option<String>>;

impl JscJsonProbe<'_> {
    fn skip_space(&mut self) {
        while self
            .bytes
            .get(self.position)
            .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\n' | b'\r'))
        {
            self.position += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_space();
        self.bytes.get(self.position).copied()
    }

    fn value(&mut self) -> ProbeResult {
        match self.peek() {
            None => Err(Some("Unexpected EOF".into())),
            Some(b'{') => {
                self.position += 1;
                self.object()
            }
            Some(b'[') => {
                self.position += 1;
                self.array()
            }
            Some(b'"') => self.string(),
            Some(b) if b.is_ascii_alphabetic() => {
                let start = self.position;
                while self
                    .bytes
                    .get(self.position)
                    .is_some_and(u8::is_ascii_alphanumeric)
                {
                    self.position += 1;
                }
                let word = String::from_utf8_lossy(&self.bytes[start..self.position]);
                match word.as_ref() {
                    "true" | "false" | "null" => Ok(()),
                    _ => Err(Some(format!("Unexpected identifier \"{word}\""))),
                }
            }
            Some(b) if b == b'-' || b.is_ascii_digit() => {
                while self.bytes.get(self.position).is_some_and(|b| {
                    b.is_ascii_digit() || matches!(b, b'-' | b'+' | b'.' | b'e' | b'E')
                }) {
                    self.position += 1;
                }
                Ok(())
            }
            Some(_) => Err(None),
        }
    }

    fn string(&mut self) -> ProbeResult {
        self.position += 1;
        while let Some(&b) = self.bytes.get(self.position) {
            self.position += 1;
            match b {
                b'\\' => self.position += 1,
                b'"' => return Ok(()),
                _ => {}
            }
        }
        Err(None)
    }

    fn object(&mut self) -> ProbeResult {
        if self.peek() == Some(b'}') {
            self.position += 1;
            return Ok(());
        }
        loop {
            match self.peek() {
                None => return Err(Some("Expected '}'".into())),
                Some(b'"') => self.string()?,
                Some(_) => return Err(None),
            }
            match self.peek() {
                Some(b':') => self.position += 1,
                Some(_) => {
                    return Err(Some(
                        "Expected ':' before value in object property definition".into(),
                    ));
                }
                None => return Err(None),
            }
            self.value()?;
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b'}') => {
                    self.position += 1;
                    return Ok(());
                }
                _ => return Err(None),
            }
        }
    }

    fn array(&mut self) -> ProbeResult {
        if self.peek() == Some(b']') {
            self.position += 1;
            return Ok(());
        }
        loop {
            self.value()?;
            match self.peek() {
                Some(b',') => self.position += 1,
                Some(b']') => {
                    self.position += 1;
                    return Ok(());
                }
                None => return Err(Some("Expected ']'".into())),
                Some(_) => return Err(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lanes/t15/claims_probe.ts`, lines OPTMAP of the original (name and message).
    #[test]
    fn parse_failures_carry_the_original_syntax_error_text() {
        let cases = [
            ("{", "SyntaxError", "JSON Parse error: Expected '}'"),
            ("", "SyntaxError", "JSON Parse error: Unexpected EOF"),
            ("{\"a\":", "SyntaxError", "JSON Parse error: Unexpected EOF"),
            ("[1", "SyntaxError", "JSON Parse error: Expected ']'"),
            (
                "nul",
                "SyntaxError",
                "JSON Parse error: Unexpected identifier \"nul\"",
            ),
            (
                "{\"a\" 1}",
                "SyntaxError",
                "JSON Parse error: Expected ':' before value in object property definition",
            ),
            (
                "[]",
                "Error",
                "Model option maps require a JSON object request body.",
            ),
            (
                "1",
                "Error",
                "Model option maps require a JSON object request body.",
            ),
        ];
        for (body, name, message) in cases {
            let error = parse_json_object(body).expect_err("the body is refused");
            let record = super::super::model_execution::thrown_error_record(&error);
            assert_eq!(record["name"], json!(name), "{body}");
            assert_eq!(record["message"], json!(message), "{body}");
        }
    }
}
