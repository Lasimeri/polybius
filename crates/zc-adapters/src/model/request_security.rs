//! Port of `apps/zcode-cli/packages/adapters/src/model/request-security.ts` (24 lines): the
//! interfaces of request protection and observation.
//!
//! `typeof globalThis.fetch` is `zc_aisdk::fetch::SharedFetch`; the provider configuration's
//! `access` is the provider package's `ProviderAccessConfig`.

use std::fmt;
use std::sync::Arc;

use zc_aisdk::fetch::SharedFetch;
use zc_contracts::Logger;
use zc_contracts::model::index::ModelRequestObservation;
use zc_net::url::address_for_message;
use zc_provider::config::provider_config::ProviderAccessConfig;

use super::model_request_headers::HeaderRecord;

/// `ModelRequestObservationSource`.
pub trait ModelRequestObservationSource: Send + Sync {
    /// Takes the observations of one request.
    fn take(&self, request_id: &str) -> Vec<ModelRequestObservation>;
}

/// What a debug text says of a secret: whether it is there.
pub(super) fn presence(secret: &Option<String>) -> &'static str {
    match secret {
        Some(_) => "present",
        None => "absent",
    }
}

/// The length of a text that can hold a secret, for a debug text.
struct Length(usize);

impl fmt::Debug for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} bytes", self.0)
    }
}

/// The names of headers with the length of each value, for a debug text.
pub(super) struct HeaderLengths<'a>(pub(super) &'a [(String, String)]);

impl fmt::Debug for HeaderLengths<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lengths = self.0.iter();
        f.debug_map()
            .entries(lengths.map(|(name, value)| (name, Length(value.len()))))
            .finish()
    }
}

/// The provider facts `protectTransport` sees. Its debug text says of the API key only whether it
/// is there, cuts the address and names the values of the headers by their lengths.
#[derive(Clone)]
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

impl fmt::Debug for ProtectTransportProviderConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProtectTransportProviderConfig")
            .field("access", &self.access)
            .field("base_url", &address_for_message(&self.base_url))
            .field("api_key", &presence(&self.api_key))
            .field("headers", &self.headers.as_deref().map(HeaderLengths))
            .finish()
    }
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
