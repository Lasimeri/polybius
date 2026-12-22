//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-attribution.ts` (106 lines): the
//! request attribution headers (header names, internal prefix stripping, session type).
//!
//! The header record is a `HeaderRecord` in the TypeScript key order.

use zc_contracts::model::index::ModelRequestSessionType;
use zc_contracts::telemetry::index::{ModelApiActorKind, ModelApiOperation};

use super::model_request_headers::{HeaderRecord, MODEL_QUERY_SOURCE_HEADER};
use super::opencode_session::is_open_code_go_base_url;
use super::runner_status::ModelStatusContext;

const MODEL_TRACE_HEADER: &str = "x-zcode-trace-id";
const MODEL_REQUEST_HEADER: &str = "x-request-id";
const MODEL_SESSION_HEADER: &str = "x-session-id";
const MODEL_QUERY_HEADER: &str = "x-query-id";
// The Coding Plan server tells main / subagent / side_chat / other sources apart by this
// request-level header. It is neither a static provider capability nor credential material: the
// call context produces it and it overrides a static header of the same name.
const MODEL_SESSION_TYPE_HEADER: &str = "x-zcode-session-type";
const SESSION_ID_INTERNAL_PREFIX: &str = "sess_";
const SESSION_ID_SUBAGENT_PREFIX: &str = "subagent_agent_";
const QUERY_ID_INTERNAL_PREFIX: &str = "query_";

/// `createModelRequestAttributionHeaders`.
pub fn create_model_request_attribution_headers(
    status_context: &ModelStatusContext,
) -> HeaderRecord {
    let session_header_value =
        normalize_model_session_id_for_attribution(status_context.session_id.as_deref());
    let query_header_value = model_query_header_value(status_context.query_id.as_deref());
    let query_source = status_context.query_source.as_deref().map(str::trim);
    // querySource is an observation label; an illegal or too long value is only left out, so
    // header validation never blocks the model request.
    let query_source_header_value =
        query_source.filter(|source| is_query_source_header_value(source));
    let open_code_session_header_value =
        if is_open_code_go_base_url(status_context.base_url.as_deref()) {
            session_header_value.clone()
        } else {
            None
        };
    // Only the attribution fields that must cross the provider network boundary become headers;
    // spans and finer detail stay in events and logs.
    let mut headers: HeaderRecord = vec![
        (
            MODEL_REQUEST_HEADER.into(),
            status_context.request_id.clone(),
        ),
        (
            MODEL_SESSION_TYPE_HEADER.into(),
            session_type_str(status_context.model_request_session_type).into(),
        ),
        (MODEL_TRACE_HEADER.into(), status_context.trace_id.clone()),
    ];
    if let Some(value) = query_header_value.filter(|v| !v.is_empty()) {
        headers.push((MODEL_QUERY_HEADER.into(), value));
    }
    if let Some(value) = query_source_header_value.filter(|v| !v.is_empty()) {
        headers.push((MODEL_QUERY_SOURCE_HEADER.into(), value.to_string()));
    }
    if let Some(value) = session_header_value.filter(|v| !v.is_empty()) {
        headers.push((MODEL_SESSION_HEADER.into(), value));
    }
    if let Some(value) = open_code_session_header_value.filter(|v| !v.is_empty()) {
        headers.push(("x-opencode-session".into(), value));
    }
    headers
}

/// `/^[A-Za-z0-9_.:-]{1,128}$/u`.
fn is_query_source_header_value(value: &str) -> bool {
    (1..=128).contains(&value.chars().count())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | ':' | '-'))
}

fn session_type_str(value: ModelRequestSessionType) -> &'static str {
    match value {
        ModelRequestSessionType::Main => "main",
        ModelRequestSessionType::Other => "other",
        ModelRequestSessionType::SideChat => "side_chat",
        ModelRequestSessionType::Subagent => "subagent",
    }
}

/// `resolveModelRequestSessionType`: the explicit type, else derived from the call's operation
/// and actor.
pub fn resolve_model_request_session_type(
    explicit_type: Option<ModelRequestSessionType>,
    operation: ModelApiOperation,
    actor_kind: ModelApiActorKind,
) -> ModelRequestSessionType {
    if let Some(explicit) = explicit_type {
        return explicit;
    }
    if operation != ModelApiOperation::AgentStep {
        return ModelRequestSessionType::Other;
    }
    match actor_kind {
        ModelApiActorKind::MainAgent => ModelRequestSessionType::Main,
        ModelApiActorKind::Subagent => ModelRequestSessionType::Subagent,
        _ => ModelRequestSessionType::Other,
    }
}

/// `normalizeModelSessionIdForAttribution`: the internal SessionId / QueryId prefixes serve only
/// CLI storage and event attribution; a provider header is a cross-network observation field and
/// never exposes implementation prefixes such as `query_` or `subagent_agent_`.
pub fn normalize_model_session_id_for_attribution(session_id: Option<&str>) -> Option<String> {
    let session_id = session_id.filter(|id| !id.is_empty())?;
    Some(strip_header_internal_prefixes(
        session_id,
        &[SESSION_ID_INTERNAL_PREFIX, SESSION_ID_SUBAGENT_PREFIX],
    ))
}

fn model_query_header_value(query_id: Option<&str>) -> Option<String> {
    let query_id = query_id.filter(|id| !id.is_empty())?;
    Some(strip_header_internal_prefixes(
        query_id,
        &[QUERY_ID_INTERNAL_PREFIX],
    ))
}

fn strip_header_internal_prefixes(value: &str, prefixes: &[&str]) -> String {
    let mut header_value = value;
    for prefix in prefixes {
        if let Some(rest) = header_value.strip_prefix(prefix)
            && !rest.is_empty()
        {
            header_value = rest;
        }
    }
    if header_value.is_empty() {
        value.to_string()
    } else {
        header_value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_internal_prefixes() {
        assert_eq!(
            normalize_model_session_id_for_attribution(Some("sess_subagent_agent_x")).as_deref(),
            Some("x")
        );
        assert_eq!(
            normalize_model_session_id_for_attribution(Some("sess_")).as_deref(),
            Some("sess_")
        );
        assert!(is_query_source_header_value("main_turn"));
        assert!(!is_query_source_header_value("a b"));
    }
}
