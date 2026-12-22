//! Port of `apps/zcode-cli/packages/adapters/src/model/provider-endpoint-routing-options.ts` (13
//! lines): the options of the provider endpoint routing factory.
//!
//! Difference from the TypeScript: `readZCodeJwt` (the vendor account's login token,
//! docs/PORTING.md section 7) is not carried.

use std::collections::BTreeMap;
use std::sync::Arc;

use zc_contracts::Logger;
use zc_contracts::interfaces::http_client_port::HttpClientPort;

/// The source headers callback (`sourceHeaders`).
pub type SourceHeaders = Arc<dyn Fn() -> BTreeMap<String, String> + Send + Sync>;

/// The runtime environment injected by bootstrap; an implementation must not change the
/// provider's persisted configuration (`ProviderEndpointRoutingFactoryOptions`).
#[derive(Clone)]
pub struct ProviderEndpointRoutingFactoryOptions {
    /// `endpointOrigin`.
    pub endpoint_origin: String,
    /// `appVersion`.
    pub app_version: Option<String>,
    /// `httpClient`.
    pub http_client: Arc<dyn HttpClientPort>,
    /// `logger`.
    pub logger: Option<Arc<dyn Logger>>,
    /// `sourceHeaders`.
    pub source_headers: Option<SourceHeaders>,
}
