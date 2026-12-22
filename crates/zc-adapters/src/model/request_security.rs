//! Port of `apps/zcode-cli/packages/adapters/src/model/request-security.ts` (24 lines): the
//! interfaces of request protection and observation.
//!
//! `typeof globalThis.fetch` is `zc_aisdk::fetch::SharedFetch`; the provider configuration's
//! `access` is the provider package's `ProviderAccessConfig`.

use std::sync::Arc;

use zc_aisdk::fetch::SharedFetch;
use zc_contracts::Logger;
use zc_contracts::model::index::ModelRequestObservation;
use zc_provider::config::provider_config::ProviderAccessConfig;

use super::model_request_headers::HeaderRecord;

/// `ModelRequestObservationSource`.
pub trait ModelRequestObservationSource: Send + Sync {
    /// Takes the observations of one request.
    fn take(&self, request_id: &str) -> Vec<ModelRequestObservation>;
}

/// The provider facts `protectTransport` sees.
#[derive(Debug, Clone)]
pub struct ProtectTransportProviderConfig {
    /// `access`.
    pub access: ProviderAccessConfig,
    /// `baseURL`.
    pub base_url: String,
    /// `apiKey`.
    pub api_key: Option<String>,
    /// `headers`.
    pub headers: Option<HeaderRecord>,
}

/// The input of [`ModelRequestSecurityPort::protect_transport`].
#[derive(Clone)]
pub struct ProtectTransportInput {
    /// `providerId`.
    pub provider_id: String,
    /// `providerConfig`.
    pub provider_config: ProtectTransportProviderConfig,
    /// `transport`.
    pub transport: SharedFetch,
}

/// `ModelRequestSecurityPort`.
pub trait ModelRequestSecurityPort: ModelRequestObservationSource {
    /// Wraps the transport of one provider.
    fn protect_transport(&self, input: ProtectTransportInput) -> SharedFetch;
}

/// The options of [`ModelRequestSecurityState::create_execution`].
#[derive(Clone, Default)]
pub struct CreateExecutionOptions {
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
}

/// The process shares only reusable resources; each model executor still holds its own request
/// state (`ModelRequestSecurityState`).
pub trait ModelRequestSecurityState: Send + Sync {
    /// Creates the per-executor port.
    fn create_execution(
        &self,
        options: CreateExecutionOptions,
    ) -> Arc<dyn ModelRequestSecurityPort>;
}
