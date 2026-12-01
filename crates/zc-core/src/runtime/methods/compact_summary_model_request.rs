//! Port of `apps/zcode-cli/packages/core/src/runtime/methods/compact-summary-model-request.ts`:
//! the summary request is streamed first; when the stream fails before any content block was
//! committed it is sent once more without streaming, unless it was cancelled, overflowed the
//! window, carried too large media, or the request itself was rejected at setup (those errors
//! belong to the request and a second transport must not hide them).
//!
//! Differences: the model is a [`CompactSummaryModel`] port. Its `stream_text` folds the
//! provider's stream into one [`CompactSummaryResult`] and reports the original's stream checks
//! as a failure ("Compact summary stream ended before finish", "... without a complete provider
//! response") together with whether a content block was committed; the AI SDK event state
//! machine (`applyCompactSummaryStreamEvent`, provider boundaries) lives in that port. Logical
//! call ids, invocation context, status sink and the fallback's log line are not ported (no
//! telemetry in the port). An error is a [`CompactRequestError`]: the parts of the original's
//! `unknown` error that the checks read.

use zc_contracts::errors::index::CoreErrorType;
use zc_rt::CancelToken;

use crate::compact::manual::TokenUsageLike;
use crate::runtime::helpers::compact_selection::PromptTooLongCause;

/// Why a model call was made (`modelCall.callCause`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactCallCause {
    /// The streamed request.
    Initial,
    /// The non-streamed retry after a failed stream.
    FallbackReplacement,
}

/// One summary request (`CompactSummaryModelRequest` after `cleanRequest`): the messages, and
/// the output limit (`options.maxOutputTokens`). The tools are the port's (the turn's tools).
#[derive(Debug, Clone, PartialEq)]
pub struct CompactSummaryModelRequest<M> {
    /// The provider messages: the selected history and the compaction prompt.
    pub messages: Vec<M>,
    /// The output limit.
    pub max_output_tokens: Option<i64>,
    /// Streamed or the fallback.
    pub call_cause: CompactCallCause,
}

/// The answer of a summary request (`RuntimeModelTextResult`, the fields compaction reads).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactSummaryResult {
    /// The text.
    pub text: String,
    /// The finish reason.
    pub finish_reason: String,
    /// `providerMetadata.rawFinishReason`.
    pub raw_finish_reason: Option<String>,
    /// The names of the tool calls in the answer.
    pub tool_call_names: Vec<String>,
    /// The usage.
    pub usage: TokenUsageLike,
}

/// What compaction reads of an error (the original walks `unknown` values).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CompactRequestError {
    /// The error's message (`error.message`).
    pub message: String,
    /// The `message` of every level of the error chain, outermost first (the message rule of
    /// `isModelContextExceededError`).
    pub messages: Vec<String>,
    /// Every `type`, `code`, `reason`, `stopReason` and context `type`/`code`/`reason` value of
    /// the chain (the marker rule).
    pub markers: Vec<String>,
    /// The texts `getPromptTooLongTokenGap` reads.
    pub cause: PromptTooLongCause,
    /// A core error's type (`isCoreError`).
    pub core_type: Option<CoreErrorType>,
    /// A core error's `retryable`; `None` for any other error.
    pub retryable: Option<bool>,
    /// The turn was cancelled (`isTurnCancellationError`).
    pub cancelled: bool,
    /// `isModelMediaTooLargeError`.
    pub media_too_large: bool,
    /// `isCompactSummarySetupFailure`: the request was rejected at setup (a model selection or
    /// configuration error, or an HTTP rejection other than 404 before the response body).
    pub setup_failure: bool,
}

impl CompactRequestError {
    /// An error of one message (a plain `Error`).
    pub fn plain(message: &str) -> CompactRequestError {
        CompactRequestError {
            message: message.to_string(),
            messages: vec![message.to_string()],
            cause: PromptTooLongCause::message(message),
            ..CompactRequestError::default()
        }
    }
}

/// A failed stream: the error and whether a content block had been committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactStreamFailure {
    /// The error.
    pub error: CompactRequestError,
    /// Content was committed: the request must not be replayed.
    pub committed_content_block: bool,
}

/// The model of the summary request.
pub trait CompactSummaryModel<M> {
    /// The streamed request, folded into one answer.
    fn stream_text(
        &mut self,
        request: &CompactSummaryModelRequest<M>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactStreamFailure>;
    /// The non-streamed request.
    fn generate_text(
        &mut self,
        request: &CompactSummaryModelRequest<M>,
        cancel: &CancelToken,
    ) -> Result<CompactSummaryResult, CompactRequestError>;
}

/// `runCompactSummaryModelRequest`: the streamed request, then at most one non-streamed retry.
pub fn run_compact_summary_model_request<M: Clone>(
    model: &mut dyn CompactSummaryModel<M>,
    request: &CompactSummaryModelRequest<M>,
    cancel: &CancelToken,
) -> Result<CompactSummaryResult, CompactRequestError> {
    let streaming = CompactSummaryModelRequest {
        call_cause: CompactCallCause::Initial,
        ..request.clone()
    };
    match model.stream_text(&streaming, cancel) {
        Ok(result) => Ok(result),
        Err(failure) => handle_compact_summary_stream_failure(model, &streaming, failure, cancel),
    }
}

fn handle_compact_summary_stream_failure<M: Clone>(
    model: &mut dyn CompactSummaryModel<M>,
    request: &CompactSummaryModelRequest<M>,
    failure: CompactStreamFailure,
    cancel: &CancelToken,
) -> Result<CompactSummaryResult, CompactRequestError> {
    let error = failure.error;
    if error.cancelled
        || cancel.is_cancelled()
        || is_model_context_exceeded_error(&error)
        || error.media_too_large
        || error.setup_failure
        || failure.committed_content_block
    {
        return Err(error);
    }
    // The stream's deltas never reached the session or the screen, so before a content block
    // is committed the request can be dropped and sent again without streaming.
    let fallback = CompactSummaryModelRequest {
        call_cause: CompactCallCause::FallbackReplacement,
        ..request.clone()
    };
    model.generate_text(&fallback, cancel)
}

/// The markers of a context overflow (`MODEL_CONTEXT_EXCEEDED_MARKERS`, model-errors.ts).
const MODEL_CONTEXT_EXCEEDED_MARKERS: &[&str] = &[
    "model_context_exceeded",
    "context_exceeded",
    "context_length_exceeded",
    "context_window_exceeded",
    "model_context_window_exceeded",
    "prompt_too_long",
];

/// `isModelContextExceededMarker` (model-errors.ts; that file is not ported and not lane t2's,
/// so the rule is here).
pub fn is_model_context_exceeded_marker(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value
            .trim_matches(zc_json::number::is_js_whitespace)
            .to_lowercase();
        MODEL_CONTEXT_EXCEEDED_MARKERS.contains(&value.as_str())
    })
}

/// `isModelContextExceededMessage` (model-errors.ts): "context" with "exceed" or "too long", or
/// "prompt" with "too long".
pub fn is_model_context_exceeded_message(value: &str) -> bool {
    let message = value
        .trim_matches(zc_json::number::is_js_whitespace)
        .to_lowercase();
    !message.is_empty()
        && ((message.contains("context") && message.contains("exceed"))
            || (message.contains("context") && message.contains("too long"))
            || (message.contains("prompt") && message.contains("too long")))
}

/// `isModelContextExceededError` (model-errors.ts): a core error of that type, a marker, or a
/// message of the chain.
pub fn is_model_context_exceeded_error(error: &CompactRequestError) -> bool {
    error.core_type == Some(CoreErrorType::ModelContextExceeded)
        || error
            .markers
            .iter()
            .any(|marker| is_model_context_exceeded_marker(Some(marker)))
        || error
            .messages
            .iter()
            .any(|message| is_model_context_exceeded_message(message))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scripted {
        stream: Option<Result<CompactSummaryResult, CompactStreamFailure>>,
        generate: Option<Result<CompactSummaryResult, CompactRequestError>>,
        calls: Vec<CompactCallCause>,
    }

    impl CompactSummaryModel<String> for Scripted {
        fn stream_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactStreamFailure> {
            self.calls.push(request.call_cause);
            self.stream.take().expect("one streamed request")
        }
        fn generate_text(
            &mut self,
            request: &CompactSummaryModelRequest<String>,
            _cancel: &CancelToken,
        ) -> Result<CompactSummaryResult, CompactRequestError> {
            self.calls.push(request.call_cause);
            self.generate.take().expect("one fallback request")
        }
    }

    fn answer(text: &str) -> CompactSummaryResult {
        CompactSummaryResult {
            text: text.to_string(),
            finish_reason: "stop".to_string(),
            ..CompactSummaryResult::default()
        }
    }

    fn request() -> CompactSummaryModelRequest<String> {
        CompactSummaryModelRequest {
            messages: vec!["m".to_string()],
            max_output_tokens: Some(20_000),
            call_cause: CompactCallCause::Initial,
        }
    }

    fn failed(error: CompactRequestError, committed: bool) -> CompactStreamFailure {
        CompactStreamFailure {
            error,
            committed_content_block: committed,
        }
    }

    #[test]
    fn a_failed_stream_falls_back_once() {
        let mut model = Scripted {
            stream: Some(Err(failed(
                CompactRequestError::plain("summary endpoint down"),
                false,
            ))),
            generate: Some(Ok(answer("<summary>s</summary>"))),
            calls: Vec::new(),
        };
        let result = run_compact_summary_model_request(&mut model, &request(), &CancelToken::new());
        assert_eq!(
            result.map(|r| r.text).as_deref(),
            Ok("<summary>s</summary>")
        );
        assert_eq!(
            model.calls,
            [
                CompactCallCause::Initial,
                CompactCallCause::FallbackReplacement
            ]
        );
    }

    #[test]
    fn some_stream_failures_do_not_fall_back() {
        let llama = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
        let cases = [
            ("overflow", failed(CompactRequestError::plain(llama), false)),
            ("committed", failed(CompactRequestError::plain("cut"), true)),
            (
                "cancelled",
                failed(
                    CompactRequestError {
                        cancelled: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
            (
                "setup",
                failed(
                    CompactRequestError {
                        setup_failure: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
            (
                "media",
                failed(
                    CompactRequestError {
                        media_too_large: true,
                        ..CompactRequestError::plain("x")
                    },
                    false,
                ),
            ),
        ];
        for (name, failure) in cases {
            let message = failure.error.message.clone();
            let mut model = Scripted {
                stream: Some(Err(failure)),
                generate: None,
                calls: Vec::new(),
            };
            let result =
                run_compact_summary_model_request(&mut model, &request(), &CancelToken::new());
            assert_eq!(result.map_err(|e| e.message), Err(message), "{name}");
            assert_eq!(model.calls, [CompactCallCause::Initial], "{name}");
        }
    }

    /// The probe's `P.overflow`: llama.cpp's message is an overflow, a bare "Bad Request" is
    /// not, a wrapped one is; a finish marker is one, "length" is not.
    #[test]
    fn overflow_recognition_equals_the_probe() {
        let llama = "request (210000 tokens) exceeds the available context size (204800 tokens), try increasing it";
        assert!(is_model_context_exceeded_error(
            &CompactRequestError::plain(llama)
        ));
        assert!(!is_model_context_exceeded_error(
            &CompactRequestError::plain("Bad Request")
        ));
        let wrapped = CompactRequestError {
            messages: vec!["wrapper".to_string(), llama.to_string()],
            ..CompactRequestError::plain("wrapper")
        };
        assert!(is_model_context_exceeded_error(&wrapped));
        assert!(!is_model_context_exceeded_marker(Some("length")));
        assert!(is_model_context_exceeded_marker(Some(
            " Model_Context_Window_Exceeded "
        )));
        let typed = CompactRequestError {
            core_type: Some(CoreErrorType::ModelContextExceeded),
            ..CompactRequestError::plain("x")
        };
        assert!(is_model_context_exceeded_error(&typed));
        assert!(is_model_context_exceeded_message("Prompt is too long"));
    }
}
