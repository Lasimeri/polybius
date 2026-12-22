//! Port of `apps/zcode-cli/packages/adapters/src/model/provider-endpoint-routing-fetch.ts` (92
//! lines): a fetch wrapper that asks the endpoint routing port where a provider request goes.
//!
//! Differences from the TypeScript: a request is always a `zc_aisdk::fetch::FetchRequest` (an
//! absolute URL string, lowercase header names), so the `Request` and `URL` input forms and the
//! unparsable-URL branch of `readRequestUrl` reduce to a URL parse check. `signal` is the
//! `cancel` token. A port failure (`PortError`) reaches the SDK as `AiError::Custom`.

use std::sync::Arc;

use serde_json::Value;
use zc_aisdk::error::AiError;
use zc_aisdk::fetch::{Fetch, FetchRequest, FetchResponse, SharedFetch};
use zc_contracts::interfaces::provider_endpoint_routing_port::{
    ProviderEndpointRoutingPort, ProviderEndpointRoutingResolveOptions,
};
use zc_contracts::tracing::tracer::TraceContext;
use zc_rt::CancelToken;

const TRACE_HEADER: &str = "x-zcode-trace-id";

/// `ProviderEndpointRoutingFetch` (`typeof globalThis.fetch`).
pub type ProviderEndpointRoutingFetch = SharedFetch;

/// The options of [`create_provider_endpoint_routing_fetch`].
#[derive(Clone)]
pub struct CreateProviderEndpointRoutingFetchOptions {
    /// `fetch`.
    pub fetch: ProviderEndpointRoutingFetch,
    /// `routingPort`.
    pub routing_port: Arc<dyn ProviderEndpointRoutingPort>,
    /// `apiKeyId`.
    pub api_key_id: Option<String>,
}

struct EndpointRoutingFetch {
    options: CreateProviderEndpointRoutingFetchOptions,
}

impl Fetch for EndpointRoutingFetch {
    fn fetch(&self, request: FetchRequest, cancel: &CancelToken) -> Result<FetchResponse, AiError> {
        let Some(request_url) = read_request_url(&request) else {
            return self.options.fetch.fetch(request, cancel);
        };
        // The configuration endpoint accepts only an id returned by the account owner; it is
        // never derived from a model PAT or a manual key.
        let api_key_id = self.options.api_key_id.clone().filter(|id| !id.is_empty());
        let decision = self
            .options
            .routing_port
            .resolve(
                &request_url,
                &ProviderEndpointRoutingResolveOptions {
                    api_key_id,
                    trace: read_trace_context(&request),
                },
                cancel,
            )
            .map_err(AiError::custom)?;
        if !decision.routed {
            return self.options.fetch.fetch(request, cancel);
        }
        let routed = routed_request(request, &decision.url, decision.headers.as_ref());
        self.options.fetch.fetch(routed, cancel)
    }
}

/// `createProviderEndpointRoutingFetch`.
pub fn create_provider_endpoint_routing_fetch(
    options: CreateProviderEndpointRoutingFetchOptions,
) -> ProviderEndpointRoutingFetch {
    Arc::new(EndpointRoutingFetch { options })
}

/// `rewriteInput` plus `routedRequestInit`: the target URL, `host` removed, the decision's
/// headers set (lowercase names, as `Headers.set` stores them).
fn routed_request(
    mut request: FetchRequest,
    target_url: &str,
    decision_headers: Option<&serde_json::Map<String, Value>>,
) -> FetchRequest {
    request.url = target_url.to_string();
    request
        .headers
        .retain(|(name, _)| !name.eq_ignore_ascii_case("host"));
    for (name, value) in decision_headers.into_iter().flatten() {
        let lower = name.to_ascii_lowercase();
        let text = match value {
            Value::String(text) => text.clone(),
            other => zc_json::stringify::to_string(other),
        };
        match request.headers.iter_mut().find(|(key, _)| *key == lower) {
            Some(entry) => entry.1 = text,
            None => request.headers.push((lower, text)),
        }
    }
    request
}

fn read_request_url(request: &FetchRequest) -> Option<String> {
    zc_net::url::Url::parse(&request.url)
        .ok()
        .map(|url| url.href())
}

fn read_trace_context(request: &FetchRequest) -> Option<TraceContext> {
    let trace_id = request.header(TRACE_HEADER)?.trim();
    if trace_id.is_empty() {
        return None;
    }
    serde_json::from_value(serde_json::json!({ "traceId": trace_id })).ok()
}
