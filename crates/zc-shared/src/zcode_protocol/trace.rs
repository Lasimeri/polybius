//! Port of `packages/shared/src/zcode-protocol/trace.ts`: the trace context a protocol message
//! may carry (W3C `traceparent` plus the product ids).

use serde::{Deserialize, Serialize};
use zc_schema::{Schema, object, string};

/// The schema of the trace context of a protocol message.
pub fn zcode_protocol_trace_schema() -> Schema {
    object([
        ("traceId", string().min(1).optional()),
        ("parentId", string().min(1).optional()),
        ("spanId", string().min(1).optional()),
        ("traceparent", string().min(1).optional()),
    ])
    .strict()
}

/// The type inferred from [`zcode_protocol_trace_schema`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZCodeProtocolTrace {
    /// The trace id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trace_id: Option<String>,
    /// The parent span id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    /// The span id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub span_id: Option<String>,
    /// The W3C `traceparent` header value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub traceparent: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn round_trips_every_key_in_declaration_order() {
        let sample = json!({
            "traceId": "t", "parentId": "p", "spanId": "s",
            "traceparent": "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01"
        });
        let parsed = zcode_protocol_trace_schema().parse(&sample).expect("valid");
        let typed: ZCodeProtocolTrace =
            zc_schema::typed::from_value(parsed.clone()).expect("typed");
        let back = serde_json::to_value(&typed).expect("serializes");
        assert_eq!(
            zc_json::stringify::to_string(&back),
            zc_json::stringify::to_string(&sample)
        );
        let empty = zcode_protocol_trace_schema()
            .parse(&json!({}))
            .expect("all optional");
        assert_eq!(empty, json!({}));
        assert_eq!(
            serde_json::to_value(ZCodeProtocolTrace::default()).expect("serializes"),
            json!({})
        );
    }

    #[test]
    fn rejects_empty_ids_and_unknown_keys() {
        let schema = zcode_protocol_trace_schema();
        assert!(!schema.safe_parse(&json!({"traceId": ""})).success);
        assert!(!schema.safe_parse(&json!({"spanId": 1})).success);
        assert!(!schema.safe_parse(&json!({"extra": true})).success);
    }
}
