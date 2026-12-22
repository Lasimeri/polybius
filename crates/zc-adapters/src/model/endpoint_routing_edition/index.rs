//! Port of `apps/zcode-cli/packages/adapters/src/model/endpoint-routing-edition/index.ts` (9
//! lines): the edition's provider endpoint routing port.
//!
//! Difference from the TypeScript: the original returns the static port of
//! `official-coding-plan-gateway.ts`, which reroutes two vendor coding-plan endpoints to the
//! vendor's gateway. That file is a vendor account feature (docs/PORTING.md section 7) and is
//! not ported, so the port here never reroutes: every decision is `{ routed: false, url }`, the
//! same decision the static port gives for every other URL.

use std::sync::Arc;

use zc_contracts::PortError;
use zc_contracts::interfaces::provider_endpoint_routing_port::{
    ProviderEndpointRoutingDecision, ProviderEndpointRoutingPort,
    ProviderEndpointRoutingResolveOptions,
};
use zc_rt::CancelToken;

use crate::model::provider_endpoint_routing_options::ProviderEndpointRoutingFactoryOptions;

struct PassThroughEndpointRoutingPort;

impl ProviderEndpointRoutingPort for PassThroughEndpointRoutingPort {
    fn resolve(
        &self,
        request_url: &str,
        _options: &ProviderEndpointRoutingResolveOptions,
        _cancel: &CancelToken,
    ) -> Result<ProviderEndpointRoutingDecision, PortError> {
        Ok(ProviderEndpointRoutingDecision {
            headers: None,
            routed: false,
            url: request_url.to_string(),
        })
    }
}

/// `createProviderEndpointRoutingPort`.
pub fn create_provider_endpoint_routing_port(
    _options: &ProviderEndpointRoutingFactoryOptions,
) -> Arc<dyn ProviderEndpointRoutingPort> {
    // The endpoint origin names the vendor gateway the not-ported reroute would target.
    Arc::new(PassThroughEndpointRoutingPort)
}
