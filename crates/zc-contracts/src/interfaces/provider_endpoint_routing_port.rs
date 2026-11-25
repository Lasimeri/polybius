//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/provider-endpoint-routing.port.ts`:
//! the dynamic endpoint decision of the model provider transport.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use zc_rt::CancelToken;

use super::session_port::PortError;
use crate::tracing::tracer::TraceContext;

/// Where a provider request goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderEndpointRoutingDecision {
    /// Extra request headers (name -> value, every value a string).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<Map<String, Value>>,
    pub routed: bool,
    pub url: String,
}

/// The `options` of [`ProviderEndpointRoutingPort::resolve`] (`signal` is the `cancel`
/// parameter).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProviderEndpointRoutingResolveOptions {
    pub api_key_id: Option<String>,
    pub trace: Option<TraceContext>,
}

/// The dynamic endpoint decision boundary of the model provider transport.
///
/// An implementation may refresh remote configuration on demand, but must never change or
/// persist the provider's baseURL.
pub trait ProviderEndpointRoutingPort: Send + Sync {
    fn resolve(
        &self,
        request_url: &str,
        options: &ProviderEndpointRoutingResolveOptions,
        cancel: &CancelToken,
    ) -> Result<ProviderEndpointRoutingDecision, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn decisions_cross_json() {
        let value = json!({ "headers": { "x-a": "1" }, "routed": true, "url": "https://h/v1" });
        let decision: ProviderEndpointRoutingDecision =
            serde_json::from_value(value.clone()).expect("reads");
        assert!(decision.routed);
        assert_eq!(serde_json::to_value(&decision).expect("writes"), value);
    }
}
