//! Port of `apps/zcode-cli/packages/adapters/src/model/model-option-map-fetch.ts` (53 lines): a
//! fetch wrapper that patches the request body with the model option maps.
//!
//! Differences from the TypeScript: a request is always a `zc_aisdk::fetch::FetchRequest` with
//! a text body or none (the `Request` object form does not exist), so the non-text body branch
//! has no Rust form. The capture is shared (`Arc<Mutex<..>>`): the TypeScript object is
//! written by the fetch and read by the runner. `JSON.parse`'s SyntaxError is the record
//! `{ name: "SyntaxError", message }` with node's message (`zc_json::js_parse`).

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{Fetch, FetchRequest, FetchResponse, SharedFetch};
use zc_json::js_parse::js_json_parse;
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
    match js_json_parse(body) {
        Ok(Value::Object(object)) => Ok(object),
        Ok(_) => Err(AiError::Message(
            "Model option maps require a JSON object request body.".into(),
        )),
        // `JSON.parse` throws its SyntaxError (the record `{ name: "SyntaxError", message }`).
        Err(message) => Err(AiError::custom(ThrownErrorRecord(json!({
            "name": "SyntaxError",
            "message": message,
        })))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `lanes/t15/claims_probe.ts`, lines OPTMAP of the original (name and message). The messages of
    /// `JSON.parse` are node's: the rows of these inputs in `lanes/t23/engine_errors_probe.out`,
    /// recorded under v26.15.0 (24.14.0, which the original's package names, is not measured).
    #[test]
    fn parse_failures_carry_the_original_syntax_error_text() {
        let end = "Unexpected end of JSON input";
        let cases = [
            (
                "{",
                "SyntaxError",
                "Expected property name or '}' in JSON at position 1 (line 1 column 2)",
            ),
            ("", "SyntaxError", end),
            ("{\"a\":", "SyntaxError", end),
            (
                "[1",
                "SyntaxError",
                "Expected ',' or ']' after array element in JSON at position 2 (line 1 column 3)",
            ),
            ("nul", "SyntaxError", end),
            (
                "{\"a\" 1}",
                "SyntaxError",
                "Expected ':' after property name in JSON at position 5 (line 1 column 6)",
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
