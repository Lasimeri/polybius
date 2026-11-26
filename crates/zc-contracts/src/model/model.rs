//! Port of `apps/zcode-cli/packages/contracts/src/model/model.ts`: the business-facing model
//! handle (`Model`), its request and options, and the selection value parser.
//!
//! Differences from the TypeScript:
//! - `Model` is a trait; `streamText` returns a boxed [`ModelEventStream`] (lanes/o4/API.md
//!   section 2) and `generateText` blocks.
//! - `abortSignal` is a `CancelToken` passed to the two request methods.
//! - The two request methods take the call-level [`ModelInvocationContext`] explicitly (the
//!   TypeScript reads it from an `AsyncLocalStorage`; lanes/q3/API.md, decision C1).
//! - The re-exported shared names keep their CLI names as type aliases of the `zc_shared`
//!   model-config types.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use zc_rt::CancelToken;

use super::index::{
    JsonSchema, ModelId, ModelInputMessage, ModelProtocolError, ModelProviderId, ModelStreamEvent,
    ModelTextResult, ModelToolContract,
};
use super::invocation_context::ModelInvocationContext;
use crate::tools::tool_search::ToolSearchCapability;

pub use zc_shared::model_selection::ModelSelection;

/// `ModelInputFormat` (the CLI name of `ModelInputFormatData`).
pub type ModelInputFormat = zc_shared::model_config::ModelInputFormatData;
/// `ModelOutputFormat` (the CLI name of `ModelOutputFormatData`).
pub type ModelOutputFormat = zc_shared::model_config::ModelOutputFormatData;
/// `EnumOptionSpec` (the CLI name of `EnumOptionSpecData`).
pub type EnumOptionSpec = zc_shared::model_config::EnumOptionSpecData;
/// `LimitOptionSpec` (the CLI name of `LimitOptionSpecData`).
pub type LimitOptionSpec = zc_shared::model_config::LimitOptionSpecData;
/// `ModelOptionSpecs`: only the CLI public name is kept; the fields come from the same data
/// schema, the provider configuration is not duplicated.
pub type ModelOptionSpecs = zc_shared::model_config::ModelOptionSpecsData;
/// `ModelProperties`.
pub type ModelProperties = zc_shared::model_config::ModelPropertiesData;
/// `ModelPropertiesInput`.
pub type ModelPropertiesInput = ModelProperties;

/// Options bound to a model handle (`ModelOptions`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelOptions {
    /// The reasoning level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning_level: Option<String>,
    /// The output token limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<i64>,
}

/// A business request to a model handle (`ModelRequest`).
#[derive(Debug, Clone, Default)]
pub struct ModelRequest {
    /// Whether tool search is on.
    pub tool_search_enabled: Option<bool>,
    /// The messages.
    pub messages: Vec<ModelInputMessage>,
    /// The tools.
    pub tools: Option<Vec<ModelToolContract>>,
    /// The response JSON Schema.
    pub response_json_schema: Option<JsonSchema>,
    /// Per-request options.
    pub options: Option<ModelOptions>,
    /// Stops the request (`abortSignal`).
    pub cancel: Option<CancelToken>,
}

/// In the first phase the results and stream events already normalized by the provider SDK are
/// kept; the old names live only at the adapter boundary, business code uses these two names.
pub type ModelResult = ModelTextResult;
/// See [`ModelResult`].
pub type ModelEvent = ModelStreamEvent;

/// The stream of a `stream_text` call (`AsyncIterable<ModelEvent>`).
pub trait ModelEventStream: Send {
    /// The next event, `Ok(None)` at the end; returns promptly once `cancel` fires.
    fn next(&mut self, cancel: &CancelToken) -> Result<Option<ModelEvent>, ModelProtocolError>;
}

/// What a model supports per request (`Model.requestCapabilities`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModelRequestCapabilities {
    /// Tool search support.
    pub tool_search: Option<ToolSearchCapability>,
}

/// A model handle bound to a provider, a model and options (`Model`).
pub trait Model: Send + Sync {
    /// Per-request capabilities.
    fn request_capabilities(&self) -> Option<ModelRequestCapabilities> {
        None
    }
    /// The provider.
    fn provider_id(&self) -> &ModelProviderId;
    /// The model.
    fn model_id(&self) -> &ModelId;
    /// The display name.
    fn display_name(&self) -> Option<&str> {
        None
    }
    /// The model's properties.
    fn properties(&self) -> &ModelProperties;
    /// The model's option specs.
    fn option_specs(&self) -> &ModelOptionSpecs;
    /// The bound options.
    fn options(&self) -> &ModelOptions;
    /// The same model with other options.
    fn bind(&self, options: Option<ModelOptions>) -> Box<dyn Model>;
    /// Generates a whole response. `invocation` is the call-level context the TypeScript keeps
    /// in an `AsyncLocalStorage` (`getCurrentModelInvocationContext()`); a wrapper merges its own
    /// additions with [`ModelInvocationContext::merged`] and passes the result on.
    fn generate_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<ModelResult, ModelProtocolError>;
    /// Streams a response (with the call-level context, see `generate_text`; an implementation
    /// that reads the context while the stream is consumed keeps its own copy).
    fn stream_text(
        &self,
        request: &ModelRequest,
        invocation: &ModelInvocationContext,
    ) -> Result<Box<dyn ModelEventStream>, ModelProtocolError>;
}

/// Validates a current `ModelSelection` value (`parseModelSelectionValue`). Old database formats
/// are converted only by versioned migrations, never by a fallback on ordinary reads.
pub fn parse_model_selection_value(value: &Value) -> Option<ModelSelection> {
    let parsed = zc_shared::model_selection::model_selection_schema()
        .safe_parse(value)
        .into_result()
        .ok()?;
    serde_json::from_value(parsed).ok()
}
