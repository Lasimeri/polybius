//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-runtime.ts` (55 lines): the AI SDK
//! runtime seam of the runner and the runner's request shape.
//!
//! Differences from the TypeScript:
//! - `AiSdkModelRuntime` is a trait over `zc_aisdk::generate_text::generate_text` and
//!   `zc_aisdk::stream_text::stream_text`; the option and result types are those of `zc_aisdk`.
//! - `AiSdkModelTextRequest` holds the contracts `ModelTextRequest` (`abortSignal` and
//!   `traceContext` are its `cancel` and `trace_context`) plus the adapter's own fields.
//! - Account features (docs/PORTING.md section 7) are not ported: `accountAccess` of
//!   `ResolvedAiSdkModel` and `refreshRuntimeHeadersBeforeAttempt` of the request do not exist;
//!   every attempt uses the bound model with the configured headers and key.

use std::ops::Deref;

use zc_aisdk::error::AiError;
use zc_aisdk::generate_text::{GenerateTextOptions, GenerateTextResult};
use zc_aisdk::stream_text::{StreamTextOptions, StreamTextResult};
use zc_contracts::model::index::ModelTextRequest;
use zc_contracts::model::model::ModelProperties;

use super::model_execution::AiSdkResolvedModel;

/// `AiSdkGenerateTextOptions`.
pub type AiSdkGenerateTextOptions = GenerateTextOptions;
/// `AiSdkGenerateTextResult`.
pub type AiSdkGenerateTextResult = GenerateTextResult;
/// `AiSdkStreamTextOptions`.
pub type AiSdkStreamTextOptions = StreamTextOptions;
/// `AiSdkStreamTextResult`.
pub type AiSdkStreamTextResult = StreamTextResult;

/// `ResolvedAiSdkModel`: the resolved model plus the model's properties.
#[derive(Clone)]
pub struct ResolvedAiSdkModel {
    /// The resolved model (`...AiSdkResolvedModel`).
    pub resolved: AiSdkResolvedModel,
    /// `properties`.
    pub properties: ModelProperties,
}

impl Deref for ResolvedAiSdkModel {
    type Target = AiSdkResolvedModel;

    fn deref(&self) -> &AiSdkResolvedModel {
        &self.resolved
    }
}

/// `AiSdkModelRuntime`.
pub trait AiSdkModelRuntime: Send + Sync {
    /// `generateText`.
    fn generate_text(
        &self,
        options: AiSdkGenerateTextOptions,
    ) -> Result<AiSdkGenerateTextResult, AiError>;
    /// `streamText`.
    fn stream_text(
        &self,
        options: AiSdkStreamTextOptions,
    ) -> Result<AiSdkStreamTextResult, AiError>;
}

/// `AiSdkModelTextRequest`.
#[derive(Clone, Default)]
pub struct AiSdkModelTextRequest {
    /// The contracts request (`extends ModelTextRequest`; `abortSignal` is its `cancel`).
    pub request: ModelTextRequest,
    /// `maxOutputTokens`.
    pub max_output_tokens: Option<i64>,
    /// The SSE idle timeout escalation number core recovery passes through.
    pub stream_idle_timeout_retry_number: Option<i64>,
    /// The provider stream boundary switch of the hidden compaction stream.
    pub preserve_provider_stream_boundaries: Option<bool>,
}

impl Deref for AiSdkModelTextRequest {
    type Target = ModelTextRequest;

    fn deref(&self) -> &ModelTextRequest {
        &self.request
    }
}

/// `defaultRuntime`: the AI SDK itself.
#[derive(Debug, Clone, Copy, Default)]
pub struct DefaultRuntime;

impl AiSdkModelRuntime for DefaultRuntime {
    fn generate_text(
        &self,
        options: AiSdkGenerateTextOptions,
    ) -> Result<AiSdkGenerateTextResult, AiError> {
        zc_aisdk::generate_text::generate_text(options)
    }

    fn stream_text(
        &self,
        options: AiSdkStreamTextOptions,
    ) -> Result<AiSdkStreamTextResult, AiError> {
        zc_aisdk::stream_text::stream_text(options)
    }
}

/// `defaultRuntime`.
pub fn default_runtime() -> std::sync::Arc<dyn AiSdkModelRuntime> {
    std::sync::Arc::new(DefaultRuntime)
}
