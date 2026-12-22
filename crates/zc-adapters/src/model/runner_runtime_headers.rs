//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-runtime-headers.ts` (68 lines): the
//! model of one attempt.
//!
//! The per-attempt refresh of runtime headers (`refreshRuntimeHeadersBeforeAttempt`) serves only
//! account models (docs/PORTING.md section 7) and is not ported: every attempt uses the bound
//! model, so `waitForHeaders` and the refresh branch of `resolveModelForAttempt` have no Rust
//! form. `RuntimeHeadersRefreshError` is kept for the classifiers that read its name.

use zc_aisdk::error::AiError;

use super::runner_runtime::{AiSdkModelTextRequest, ResolvedAiSdkModel};

/// `RuntimeHeadersRefreshError`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeHeadersRefreshError {
    /// The message of the cause.
    pub message: String,
}

impl RuntimeHeadersRefreshError {
    /// `name`.
    pub const NAME: &'static str = "RuntimeHeadersRefreshError";
}

impl std::fmt::Display for RuntimeHeadersRefreshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RuntimeHeadersRefreshError {}

/// The input of [`resolve_model_for_attempt`].
pub struct ResolveModelForAttemptInput<'a> {
    /// `attempt`.
    pub attempt: u32,
    /// `request`.
    pub request: &'a AiSdkModelTextRequest,
    /// `resolveModel`.
    pub resolve_model: &'a (dyn Fn() -> Result<ResolvedAiSdkModel, AiError> + Send + Sync),
}

/// `resolveModelForAttempt`: checks the cancellation, then the bound model.
pub fn resolve_model_for_attempt(
    input: ResolveModelForAttemptInput<'_>,
) -> Result<ResolvedAiSdkModel, AiError> {
    if let Some(cancel) = &input.request.cancel {
        cancel.check()?;
    }
    (input.resolve_model)()
}
