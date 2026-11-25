//! Port of `apps/zcode-cli/packages/contracts/src/interfaces/off-peak.port.ts`: the idle-time
//! task creation boundary.
//!
//! A sibling of `AutomationPort`. `create` returns a discriminated union instead of throwing:
//! the failure classification (quota 3103 / eligibility 3101 / network and so on) must survive
//! the CLI <-> host protocol intact up to the handler, so the model gets a stable, actionable
//! error hint; it must never degrade to matching on a message string.
//!
//! This file is flagged as a Z.ai account feature (off-peak): only its types are ported
//! (PORTING.md section 7). The two type-guard predicates `isOffPeakQuotaFailure` and
//! `isOffPeakEligibilityFailure` are behaviour and are left out; a caller matches on
//! [`OffPeakCreateOutcome::Failed`] and its `error_category`.

use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::session_port::PortError;
use crate::tools::off_peak::{OffPeakCreateInput, OffPeakTaskSummary};

/// `"client_validation" | "ticket_request" | "local_persist"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakCreateFailureStage {
    /// `"client_validation"`
    #[serde(rename = "client_validation")]
    ClientValidation,
    /// `"ticket_request"`
    #[serde(rename = "ticket_request")]
    TicketRequest,
    /// `"local_persist"`
    #[serde(rename = "local_persist")]
    LocalPersist,
}

/// Why creating an idle-time task failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OffPeakCreateErrorCategory {
    /// `"client_validation"`
    #[serde(rename = "client_validation")]
    ClientValidation,
    /// `"eligibility_3101"`
    #[serde(rename = "eligibility_3101")]
    Eligibility3101,
    /// `"quota_3103"`
    #[serde(rename = "quota_3103")]
    Quota3103,
    /// `"network"`
    #[serde(rename = "network")]
    Network,
    /// `"invalid_response"`
    #[serde(rename = "invalid_response")]
    InvalidResponse,
    /// `"local_persist"`
    #[serde(rename = "local_persist")]
    LocalPersist,
    /// `"unknown"`
    #[serde(rename = "unknown")]
    Unknown,
}

/// `{ ok: true, task } | { ok: false, failureStage, errorCategory, errorCode }`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OffPeakCreateOutcome {
    /// The task was created.
    Created { task: OffPeakTaskSummary },
    /// The task was not created.
    Failed {
        failure_stage: OffPeakCreateFailureStage,
        error_category: OffPeakCreateErrorCategory,
        error_code: String,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct OffPeakCreateOutcomeWire {
    ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    task: Option<OffPeakTaskSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    failure_stage: Option<OffPeakCreateFailureStage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error_category: Option<OffPeakCreateErrorCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error_code: Option<String>,
}

impl Serialize for OffPeakCreateOutcome {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let wire = match self {
            OffPeakCreateOutcome::Created { task } => OffPeakCreateOutcomeWire {
                ok: true,
                task: Some(task.clone()),
                failure_stage: None,
                error_category: None,
                error_code: None,
            },
            OffPeakCreateOutcome::Failed {
                failure_stage,
                error_category,
                error_code,
            } => OffPeakCreateOutcomeWire {
                ok: false,
                task: None,
                failure_stage: Some(*failure_stage),
                error_category: Some(*error_category),
                error_code: Some(error_code.clone()),
            },
        };
        wire.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for OffPeakCreateOutcome {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = OffPeakCreateOutcomeWire::deserialize(deserializer)?;
        if wire.ok {
            let task = wire.task.ok_or_else(|| D::Error::missing_field("task"))?;
            return Ok(OffPeakCreateOutcome::Created { task });
        }
        Ok(OffPeakCreateOutcome::Failed {
            failure_stage: wire
                .failure_stage
                .ok_or_else(|| D::Error::missing_field("failureStage"))?,
            error_category: wire
                .error_category
                .ok_or_else(|| D::Error::missing_field("errorCategory"))?,
            error_code: wire
                .error_code
                .ok_or_else(|| D::Error::missing_field("errorCode"))?,
        })
    }
}

/// What the executor knows about the call that creates an idle-time task.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OffPeakCreateContext {
    /// The session of the current tool call; the idle-time task is bound to it (its first run
    /// resumes this session, like CronCreate's targetTaskId).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// The idle-time task creation boundary.
pub trait OffPeakPort: Send + Sync {
    fn create(
        &self,
        input: &OffPeakCreateInput,
        context: Option<&OffPeakCreateContext>,
    ) -> Result<OffPeakCreateOutcome, PortError>;
    fn list(&self) -> Result<Vec<OffPeakTaskSummary>, PortError>;
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn outcomes_are_discriminated_by_ok() {
        let failed = json!({ "ok": false, "failureStage": "ticket_request", "errorCategory": "quota_3103", "errorCode": "3103" });
        let parsed: OffPeakCreateOutcome = serde_json::from_value(failed.clone()).expect("reads");
        assert!(matches!(
            parsed,
            OffPeakCreateOutcome::Failed {
                error_category: OffPeakCreateErrorCategory::Quota3103,
                ..
            }
        ));
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), failed);
        let created = json!({ "ok": true, "task": { "offPeakTaskId": "o", "title": "t", "status": "queued", "createdAt": 1 } });
        let parsed: OffPeakCreateOutcome = serde_json::from_value(created.clone()).expect("reads");
        assert_eq!(serde_json::to_value(&parsed).expect("writes"), created);
    }
}
