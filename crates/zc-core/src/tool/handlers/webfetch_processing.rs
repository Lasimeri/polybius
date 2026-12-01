//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/webfetch-processing.ts`: the answer to
//! the call's prompt from the fetched page, by the session's model (`context.model`), or the
//! page itself for a preapproved documentation URL that serves markdown.
//!
//! Differences: the model call goes through the context's `ToolModelPort` (one user message, no
//! tools, the output limit `min(4096, max)`; the lowest reasoning level of
//! `auxiliaryModelOptions` is the port's business); the model invocation metadata
//! (`runWithModelInvocationContext`: query source `web_fetch_processing`) is not carried, the port
//! has no telemetry.

use serde_json::Value;
use zc_contracts::errors::index::{CoreErrorType, CreateCoreErrorOptions, create_core_error};
use zc_contracts::model::index::{ModelInputMessage, ModelMessageContent, ModelMessageRole};
use zc_contracts::tools::webfetch::WebFetchInput;

use crate::tool::handlers::webfetch_constants::{MAX_MODEL_INPUT_CHARS, WEBFETCH_TOOL_NAME};
use crate::tool::handlers::webfetch_content::truncate_content_for_model;
use crate::tool::handlers::webfetch_errors::{WebFetchErrorCode, fields, web_fetch_error};
use crate::tool::handlers::webfetch_types::CachedFetchContent;
use crate::tool::types::{ToolError, ToolExecutionContext};

/// The text the model reads and whether the page was cut before processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessedContent {
    /// The answer.
    pub result: String,
    /// The page was cut for the processing model.
    pub truncated: bool,
}

/// Answers `input.prompt` from `fetched`.
pub fn process_fetched_content(
    input: &WebFetchInput,
    fetched: &CachedFetchContent,
    context: &ToolExecutionContext,
    preapproved_url: bool,
) -> Result<ProcessedContent, ToolError> {
    if should_return_markdown_directly(fetched, preapproved_url) {
        return Ok(ProcessedContent {
            result: fetched.content.clone(),
            truncated: false,
        });
    }
    let Some(model) = &context.model else {
        let mut details = serde_json::Map::new();
        details.insert(
            "toolCallId".to_string(),
            Value::from(context.tool_call_id.as_str()),
        );
        details.insert("toolName".to_string(), Value::from(WEBFETCH_TOOL_NAME));
        return Err(Box::new(create_core_error(
            CoreErrorType::ConfigurationError,
            "Model is not configured for WebFetch prompt processing",
            Some(CreateCoreErrorOptions {
                context: Some(details),
                recoverable: Some(false),
                ..CreateCoreErrorOptions::default()
            }),
        )));
    };
    let (content, truncated) = truncate_content_for_model(&fetched.content);
    let messages = [ModelInputMessage {
        role: ModelMessageRole::User,
        content: ModelMessageContent::Text(build_processing_prompt(
            &content,
            &input.prompt,
            preapproved_url,
        )),
        cache_control: None,
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        is_error: None,
        provider_id: None,
        model_id: None,
    }];
    let max_output_tokens = model.max_output_tokens().min(4096);
    match model.generate_text(&messages, max_output_tokens, &context.cancel) {
        Ok(text) => {
            let text = text.trim_matches(zc_json::number::is_js_whitespace);
            Ok(ProcessedContent {
                result: if text.is_empty() {
                    "WebFetch completed, but the extraction model returned no text.".to_string()
                } else {
                    text.to_string()
                },
                truncated,
            })
        }
        Err(message) => Err(web_fetch_error(
            WebFetchErrorCode::ProcessingFailed,
            &message,
            fields(&[("url", Value::from(fetched.final_url.as_str()))]),
            None,
        )),
    }
}

fn should_return_markdown_directly(fetched: &CachedFetchContent, preapproved_url: bool) -> bool {
    preapproved_url
        && fetched
            .content_type
            .to_lowercase()
            .contains("text/markdown")
        && fetched.content.encode_utf16().count() < MAX_MODEL_INPUT_CHARS
}

/// The processing prompt: the page between `---` lines, the call's prompt, the instruction
/// (free for preapproved documentation, quoting rules otherwise).
pub fn build_processing_prompt(content: &str, prompt: &str, preapproved_url: bool) -> String {
    let instruction = if preapproved_url {
        "Provide a concise response based on the content above. Include relevant details, code examples, and documentation excerpts as needed.".to_string()
    } else {
        [
            "Provide a concise response based only on the content above. In your response:",
            " - Enforce a strict 125-character maximum for quotes from any source document. Open Source Software is ok as long as we respect the license.",
            " - Use quotation marks for exact language from articles; any language outside of the quotation should never be word-for-word the same.",
            " - You are not a lawyer and never comment on the legality of your own prompts and responses.",
            " - Never produce or reproduce exact song lyrics.",
        ]
        .join("\n")
    };
    format!("\nWeb page content:\n---\n{content}\n---\n\n{prompt}\n\n{instruction}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::types::ToolModelPort;
    use std::sync::{Arc, Mutex};
    use zc_rt::CancelToken;

    struct Model {
        answer: Result<String, String>,
        seen: Mutex<Vec<(String, i64)>>,
    }

    impl ToolModelPort for Model {
        fn max_output_tokens(&self) -> i64 {
            3000
        }
        fn generate_text(
            &self,
            messages: &[ModelInputMessage],
            max_output_tokens: i64,
            _cancel: &CancelToken,
        ) -> Result<String, String> {
            let ModelMessageContent::Text(text) = &messages[0].content else {
                panic!("a text message");
            };
            self.seen
                .lock()
                .unwrap()
                .push((text.clone(), max_output_tokens));
            self.answer.clone()
        }
    }

    fn fetched(content: &str, content_type: &str) -> CachedFetchContent {
        CachedFetchContent {
            artifact_path: None,
            artifact_uri: None,
            bytes: 10,
            content: content.to_string(),
            content_type: content_type.to_string(),
            final_url: "https://example.com/".to_string(),
            redirects: Vec::new(),
            size_bytes: content.len(),
            status: 200,
            status_text: "OK".to_string(),
        }
    }

    fn input(url: &str, prompt: &str) -> WebFetchInput {
        WebFetchInput {
            url: url.to_string(),
            prompt: prompt.to_string(),
        }
    }

    fn context(model: Option<Arc<Model>>) -> ToolExecutionContext {
        let mut context = ToolExecutionContext::new("call_1", "s", "/w", "/w", CancelToken::new());
        context.model = model.map(|model| model as Arc<dyn ToolModelPort>);
        context
    }

    /// The prompts and answers the original printed (lanes/t3/webfetch_probe.ts, `process`
    /// lines).
    #[test]
    fn processing_follows_the_original() {
        let model = Arc::new(Model {
            answer: Ok("  An answer.  ".to_string()),
            seen: Mutex::new(Vec::new()),
        });
        let answer = process_fetched_content(
            &input("https://example.com/", "What is it?"),
            &fetched("Body text", "text/html"),
            &context(Some(model.clone())),
            false,
        )
        .unwrap();
        assert_eq!(answer.result, "An answer.");
        assert_eq!(
            model.seen.lock().unwrap()[0],
            (
                "\nWeb page content:\n---\nBody text\n---\n\nWhat is it?\n\nProvide a concise response based only on the content above. In your response:\n - Enforce a strict 125-character maximum for quotes from any source document. Open Source Software is ok as long as we respect the license.\n - Use quotation marks for exact language from articles; any language outside of the quotation should never be word-for-word the same.\n - You are not a lawyer and never comment on the legality of your own prompts and responses.\n - Never produce or reproduce exact song lyrics.\n".to_string(),
                3000
            )
        );
        let empty = Arc::new(Model {
            answer: Ok(String::new()),
            seen: Mutex::new(Vec::new()),
        });
        let answer = process_fetched_content(
            &input("https://docs.python.org/3/", "Summarize"),
            &fetched("Doc text", "text/html"),
            &context(Some(empty.clone())),
            true,
        )
        .unwrap();
        assert_eq!(
            answer.result,
            "WebFetch completed, but the extraction model returned no text."
        );
        assert_eq!(
            empty.seen.lock().unwrap()[0].0,
            "\nWeb page content:\n---\nDoc text\n---\n\nSummarize\n\nProvide a concise response based on the content above. Include relevant details, code examples, and documentation excerpts as needed.\n"
        );
        let direct = process_fetched_content(
            &input("https://docs.python.org/3/", "Summarize"),
            &fetched("# Doc", "text/markdown; charset=utf-8"),
            &context(None),
            true,
        )
        .unwrap();
        assert_eq!(direct.result, "# Doc");
        let missing = process_fetched_content(
            &input("https://example.com/", "x"),
            &fetched("b", "text/html"),
            &context(None),
            false,
        )
        .unwrap_err();
        assert_eq!(
            missing.message,
            "Model is not configured for WebFetch prompt processing"
        );
        let failing = Arc::new(Model {
            answer: Err("model down".to_string()),
            seen: Mutex::new(Vec::new()),
        });
        let failed = process_fetched_content(
            &input("https://example.com/", "x"),
            &fetched("b", "text/html"),
            &context(Some(failing)),
            false,
        )
        .unwrap_err();
        assert_eq!(failed.message, "model down");
    }
}
