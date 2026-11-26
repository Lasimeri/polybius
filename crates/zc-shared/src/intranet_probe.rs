//! Port of `packages/shared/src/intranetProbe.ts`: the shapes of the intranet reachability
//! probe.
//!
//! The target union distinguishes on `kind`; a target without `kind` is a TCP target.

use serde::{Deserialize, Serialize};

use crate::zcode_task_types_core::{js_number_opt, literal_tag, tagged_union};

literal_tag!(
    /// The tag of a TCP target.
    IntranetProbeTcpKind => "tcp"
);
literal_tag!(
    /// The tag of a service target.
    IntranetProbeServiceKind => "service"
);

/// A TCP connect target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeTcpTarget {
    /// The unique target id; `host:port` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// `"tcp"` or absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<IntranetProbeTcpKind>,
    /// The host.
    pub host: String,
    /// The port, 22 (SSH) by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The timeout of one probe, 800 ms by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

/// An HTTP probe service target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeServiceTarget {
    /// The unique target id; the URL when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Always `"service"`.
    pub kind: IntranetProbeServiceKind,
    /// The URL of the intranet probe service, provided by the caller through `.env`.
    pub url: String,
    /// The marker the service is expected to return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_marker: Option<String>,
    /// A simple token, sent in the `x-zcode-intranet-token` request header.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// The timeout of one probe, 800 ms by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
}

tagged_union!(
    /// A probe target.
    pub enum IntranetProbeTarget("kind") {
        /// An HTTP probe service.
        Service(IntranetProbeServiceTarget) = "service",
    }
    else
    /// A TCP target (`kind` is `"tcp"` or absent).
    Tcp(IntranetProbeTcpTarget)
);

/// A probe request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeRequest {
    /// The targets.
    pub targets: Vec<IntranetProbeTarget>,
    /// The attempts per target, 2 by default, within [1, 3].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attempts: Option<u64>,
    /// How many reachable targets mean "on the intranet"; 1 by default (any target).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_success_count: Option<u64>,
}

/// The result for a TCP target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeTcpTargetResult {
    /// The target id.
    pub target_id: String,
    /// Always `"tcp"`.
    pub kind: IntranetProbeTcpKind,
    /// The host.
    pub host: String,
    /// The port.
    pub port: u16,
    /// Whether it was reached.
    pub reachable: bool,
    /// The attempts made.
    pub attempt_count: u64,
    /// The latency in milliseconds when reachable, `null` otherwise.
    #[serde(with = "js_number_opt")]
    pub latency_ms: Option<f64>,
    /// The reason of the last failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The result for a service target.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeServiceTargetResult {
    /// The target id.
    pub target_id: String,
    /// Always `"service"`.
    pub kind: IntranetProbeServiceKind,
    /// The URL.
    pub url: String,
    /// Whether it was reached.
    pub reachable: bool,
    /// The attempts made.
    pub attempt_count: u64,
    /// The latency in milliseconds when reachable, `null` otherwise.
    #[serde(with = "js_number_opt")]
    pub latency_ms: Option<f64>,
    /// The marker the service returned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
    /// The reason of the last failure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

tagged_union!(
    /// The result for one target.
    pub enum IntranetProbeTargetResult("kind") {
        /// A TCP target.
        Tcp(IntranetProbeTcpTargetResult) = "tcp",
        /// A service target.
        Service(IntranetProbeServiceTargetResult) = "service",
    }
);

/// The probe strategy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IntranetProbeStrategy {
    /// `"tcp-connect"`
    TcpConnect,
    /// `"service-http"`
    ServiceHttp,
    /// `"mixed"`
    Mixed,
}

/// The probe verdict.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntranetProbeResult {
    /// The final intranet verdict.
    pub is_intranet: bool,
    /// How many targets were reached.
    pub reached_target_count: u64,
    /// The threshold.
    pub required_success_count: u64,
    /// How many targets took part.
    pub total_targets: u64,
    /// When it was checked (epoch milliseconds).
    pub checked_at: i64,
    /// The strategy.
    pub strategy: IntranetProbeStrategy,
    /// One result per target.
    pub results: Vec<IntranetProbeTargetResult>,
}

/// The answer of the probe service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntranetProbeServiceResponse {
    /// Whether the service is healthy.
    pub ok: bool,
    /// Its marker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub marker: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn targets_without_kind_are_tcp() {
        let request: IntranetProbeRequest = serde_json::from_value(json!({
            "targets": [{"host": "10.0.0.1"}, {"kind": "service", "url": "http://p/probe"}],
            "attempts": 2
        }))
        .expect("deserializes");
        assert!(matches!(request.targets[0], IntranetProbeTarget::Tcp(_)));
        assert!(matches!(
            request.targets[1],
            IntranetProbeTarget::Service(_)
        ));
    }

    #[test]
    fn result_round_trips_with_null_latency() {
        let value = json!({
            "isIntranet": false, "reachedTargetCount": 0, "requiredSuccessCount": 1,
            "totalTargets": 1, "checkedAt": 5, "strategy": "tcp-connect",
            "results": [{"targetId": "h:22", "kind": "tcp", "host": "h", "port": 22,
                "reachable": false, "attemptCount": 2, "latencyMs": null, "error": "timeout"}]
        });
        let typed: IntranetProbeResult = serde_json::from_value(value.clone()).expect("typed");
        assert_eq!(
            zc_json::stringify::to_string(&serde_json::to_value(&typed).expect("serializes")),
            zc_json::stringify::to_string(&value)
        );
    }
}
