//! Port of `apps/zcode-cli/packages/adapters/src/model/request-security-edition/recovery.ts` (26
//! lines): the request verification recovery of this edition, which recovers nothing.

use serde_json::Value;

use crate::model::model_execution::{AiSdkProviderKind, ProviderBusinessError};
use crate::model::model_request_headers::HeaderRecord;
use crate::model::runner_runtime::{AiSdkModelTextRequest, ResolvedAiSdkModel};

/// `RequestVerificationRetry`: never claims a failure, never adds an attempt.
#[derive(Debug, Clone, Copy, Default)]
pub struct RequestVerificationRetry;

impl RequestVerificationRetry {
    /// `new RequestVerificationRetry(request, model)`.
    pub fn new(_request: &AiSdkModelTextRequest, _model: &ResolvedAiSdkModel) -> Self {
        RequestVerificationRetry
    }

    /// `extraAttempts`.
    pub fn extra_attempts(&self) -> u32 {
        0
    }

    /// `takeReason()`.
    pub fn take_reason(&self) -> &'static str {
        "model-request"
    }

    /// `claim(error, blocked)`.
    pub fn claim(&self, _error: &Value, _blocked: bool) -> bool {
        false
    }
}

/// `isRequestVerificationRejection`.
pub fn is_request_verification_rejection(_error: &Value) -> bool {
    false
}

/// The input of [`create_request_verification_empty_stream_error`].
pub struct RequestVerificationEmptyStreamInput<'a> {
    /// `accountMode`.
    pub account_mode: Option<&'a str>,
    /// `headers`.
    pub headers: Option<&'a HeaderRecord>,
    /// `providerId`.
    pub provider_id: &'a str,
    /// `providerKind`.
    pub provider_kind: AiSdkProviderKind,
}

/// `createRequestVerificationEmptyStreamError`.
pub fn create_request_verification_empty_stream_error(
    _input: RequestVerificationEmptyStreamInput<'_>,
) -> Option<ProviderBusinessError> {
    None
}
