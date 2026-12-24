//! Port of `apps/zcode-cli/packages/adapters/src/model/runner-attribution.ts` (106 lines): the
//! request attribution headers (header names, internal prefix stripping, session type).
//!
//! RECORDED DEVIATION: a model request carries nothing that identifies this program or lets a
//! session be followed. The original sends six headers to every provider: `x-request-id`,
//! `x-zcode-session-type`, `x-zcode-trace-id`, `x-query-id`, `x-zcode-query-source` and
//! `x-session-id`. This program sends none of them; the ids stay in the events, the logs and the
//! debug record. With them went the header form of the query id, the check of the query source
//! and the text of the session type, which nothing else used.
//!
//! The seventh, `x-opencode-session`, is the OpenCode Go API's own session header. The original
//! sends it to that API alone and so does this port; whether that API works without it is
//! unknown.

use zc_contracts::model::index::ModelRequestSessionType;
use zc_contracts::telemetry::index::{ModelApiActorKind, ModelApiOperation};

use super::model_request_headers::HeaderRecord;
use super::opencode_session::is_open_code_go_base_url;
use super::runner_status::ModelStatusContext;

const OPENCODE_SESSION_HEADER: &str = "x-opencode-session";
const SESSION_ID_INTERNAL_PREFIX: &str = "sess_";
const SESSION_ID_SUBAGENT_PREFIX: &str = "subagent_agent_";

/// `createModelRequestAttributionHeaders`: empty but for the OpenCode Go API.
pub fn create_model_request_attribution_headers(
    status_context: &ModelStatusContext,
) -> HeaderRecord {
    attribution_headers(
        status_context.base_url.as_deref(),
        status_context.session_id.as_deref(),
    )
}

fn attribution_headers(base_url: Option<&str>, session_id: Option<&str>) -> HeaderRecord {
    if !is_open_code_go_base_url(base_url) {
        return HeaderRecord::new();
    }
    normalize_model_session_id_for_attribution(session_id)
        .map(|value| (OPENCODE_SESSION_HEADER.into(), value))
        .into_iter()
        .collect()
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

/// `normalizeModelSessionIdForAttribution`: the internal SessionId prefixes serve only CLI
/// storage and event attribution; a provider field is a cross-network observation field and
/// never exposes implementation prefixes such as `subagent_agent_`.
pub fn normalize_model_session_id_for_attribution(session_id: Option<&str>) -> Option<String> {
    let session_id = session_id.filter(|id| !id.is_empty())?;
    Some(strip_header_internal_prefixes(
        session_id,
        &[SESSION_ID_INTERNAL_PREFIX, SESSION_ID_SUBAGENT_PREFIX],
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
    header_value.to_string()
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
    }

    #[test]
    fn only_the_opencode_go_api_gets_a_session_header() {
        let session = Some("sess_abc");
        assert_eq!(
            attribution_headers(Some("https://opencode.ai/zen/go/v1"), session),
            [("x-opencode-session".to_string(), "abc".to_string())]
        );
        assert!(attribution_headers(Some("https://opencode.ai/zen/go/v1"), None).is_empty());
        for other in [None, Some("https://opencode.ai/v1"), Some("http://a.b/v1")] {
            assert!(attribution_headers(other, session).is_empty(), "{other:?}");
        }
    }
}
