//! Port of `apps/zcode-cli/packages/core/src/workflow/expert/failures.ts` (158 lines).
//!
//! The caught `unknown` is the runtime's caught value, [`RuntimeError`] (the type the workflow's
//! callers hold when they catch, as `runtime/methods/turn.rs` and the tool call runner do). The
//! original's `errorChain` walks `error.cause`; here an entry of the chain is one of:
//! - a [`RuntimeError`]: a `ThrownError` that carries a `CoreError` is that `CoreError`
//!   (`isCoreError` holds); its `cause` is `ThrownError::cause`, else the `CoreError`'s cause;
//!   a cancellation is an `AbortError` whose only property read here is the `code` of a
//!   `CancelReason::Fault` (the original's abort reason is that error);
//! - a [`CoreError`] (a cause given to `createCoreError`);
//! - any other `std::error::Error` cause: no property the original reads; its `source()` is
//!   its cause. A [`ForeignThrownError`] cause is the `RuntimeError` it carries.
//!
//! The properties the original reads (`code`, `type`, `reason`, `context.reason`, `retryable`,
//! `context.retryable`) are read from the fields that carry them. A plain thrown value has no
//! own `type`, `reason` or `retryable` field in the port (see STATUS.md, Requests): for it those
//! properties read as absent, as for an `Error` without them. Rust values have no cycles, so the
//! original's `WeakSet` guard is not needed; the depth bound of 8 is kept.

use std::error::Error;

use serde_json::{Map, Value};
use zc_contracts::errors::index::{CoreError, CoreErrorType};
use zc_contracts::workflow::index::{
    ExpertWorkflowRunSnapshot, WorkflowActivitySnapshot, WorkflowFailure, WorkflowFailureKind,
    WorkflowNodeStatus, WorkflowRecoveryAction, WorkflowRecoveryActionKind,
};
use zc_rt::CancelReason;

use crate::runtime::types::RuntimeError;
use crate::tool::types::ForeignThrownError;

pub fn latest_workflow_activity(
    snapshot: &ExpertWorkflowRunSnapshot,
) -> Option<&WorkflowActivitySnapshot> {
    snapshot.activities.iter().rev().find(|activity| {
        activity.status == WorkflowNodeStatus::Failed
            || activity.status == WorkflowNodeStatus::Active
            || snapshot.current_phase.as_deref() == Some(activity.phase.as_str())
    })
}

pub fn workflow_failure_from_error(
    error: &RuntimeError,
    message: &str,
    activity: Option<&WorkflowActivitySnapshot>,
) -> WorkflowFailure {
    let kind = workflow_failure_kind(error);
    let code = workflow_failure_code(error);
    let truthy = |value: Option<&String>| value.filter(|text| !text.is_empty()).cloned();
    WorkflowFailure {
        activity_id: activity
            .map(|activity| activity.activity_id.clone())
            .filter(|id| !id.is_empty()),
        code,
        kind,
        message: message.to_string(),
        node_id: truthy(activity.and_then(|activity| activity.node_id.as_ref())),
        phase: activity
            .map(|activity| activity.phase.clone())
            .filter(|phase| !phase.is_empty()),
        recoverable: kind != WorkflowFailureKind::Cancelled,
        retryable: workflow_failure_retryable(kind, error),
        session_id: truthy(activity.and_then(|activity| activity.session_id.as_ref())),
        trace_id: truthy(activity.and_then(|activity| activity.trace_id.as_ref())),
        turn_id: truthy(activity.and_then(|activity| activity.turn_id.as_ref())),
    }
}

pub fn workflow_recovery_actions(failure: &WorkflowFailure) -> Vec<WorkflowRecoveryAction> {
    let truthy = |value: &Option<String>| value.clone().filter(|text| !text.is_empty());
    let scoped = |action: WorkflowRecoveryActionKind, label: &str, destructive: Option<bool>| {
        WorkflowRecoveryAction {
            action,
            activity_id: truthy(&failure.activity_id),
            destructive,
            label: label.to_string(),
            node_id: truthy(&failure.node_id),
            phase: truthy(&failure.phase),
        }
    };
    vec![
        scoped(WorkflowRecoveryActionKind::Retry, "Retry", None),
        scoped(
            WorkflowRecoveryActionKind::RetryWithCurrentModel,
            "Retry with current model",
            None,
        ),
        scoped(
            WorkflowRecoveryActionKind::Cancel,
            "Cancel workflow",
            Some(true),
        ),
    ]
}

/// One value of the cause chain (see the module text).
#[derive(Clone, Copy)]
enum ChainEntry<'a> {
    Runtime(&'a RuntimeError),
    Core(&'a CoreError),
    Other(&'a (dyn Error + 'static)),
}

/// The properties of an entry that the original reads through `asRecord`.
struct EntryRecord<'a> {
    /// `isCoreError(entry) ? entry.type : undefined`.
    core_type: Option<CoreErrorType>,
    /// `rawStringValue(record.code)`.
    code: &'a str,
    /// `rawStringValue(record.type)`.
    type_: &'a str,
    /// `rawStringValue(record.reason ?? asRecord(record.context).reason)`.
    reason: &'a str,
    /// `typeof record.retryable === "boolean" ? record.retryable : undefined`.
    retryable: Option<bool>,
    /// `asRecord(record.context)`.
    context: Option<&'a Map<String, Value>>,
}

fn context_string<'a>(context: Option<&'a Map<String, Value>>, key: &str) -> &'a str {
    context
        .and_then(|context| context.get(key))
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn core_record(core: &CoreError) -> EntryRecord<'_> {
    EntryRecord {
        core_type: Some(core.type_),
        code: &core.code,
        type_: core.type_.as_str(),
        reason: context_string(core.context.as_ref(), "reason"),
        retryable: Some(core.retryable),
        context: core.context.as_ref(),
    }
}

const EMPTY_RECORD: EntryRecord<'static> = EntryRecord {
    core_type: None,
    code: "",
    type_: "",
    reason: "",
    retryable: None,
    context: None,
};

fn entry_record<'a>(entry: ChainEntry<'a>) -> EntryRecord<'a> {
    match entry {
        ChainEntry::Core(core) => core_record(core),
        ChainEntry::Runtime(RuntimeError::Thrown(thrown)) => match thrown.core.as_deref() {
            Some(core) => core_record(core),
            None => {
                let context = thrown.context.as_deref();
                EntryRecord {
                    core_type: None,
                    code: thrown.code.as_deref().unwrap_or(""),
                    type_: "",
                    reason: context_string(context, "reason"),
                    retryable: None,
                    context,
                }
            }
        },
        ChainEntry::Runtime(RuntimeError::Cancelled(CancelReason::Fault { code, .. })) => {
            EntryRecord {
                code,
                ..EMPTY_RECORD
            }
        }
        ChainEntry::Runtime(RuntimeError::Cancelled(_)) | ChainEntry::Other(_) => EMPTY_RECORD,
    }
}

fn entry_of_cause<'a>(cause: &'a (dyn Error + 'static)) -> ChainEntry<'a> {
    if let Some(runtime) = cause.downcast_ref::<RuntimeError>() {
        ChainEntry::Runtime(runtime)
    } else if let Some(core) = cause.downcast_ref::<CoreError>() {
        ChainEntry::Core(core)
    } else if let Some(foreign) = cause.downcast_ref::<ForeignThrownError>() {
        ChainEntry::Runtime(&foreign.0)
    } else {
        ChainEntry::Other(cause)
    }
}

fn core_cause(core: &CoreError) -> Option<ChainEntry<'_>> {
    core.cause
        .as_deref()
        .map(|cause| entry_of_cause(cause as &(dyn Error + 'static)))
}

fn next_entry(entry: ChainEntry<'_>) -> Option<ChainEntry<'_>> {
    match entry {
        ChainEntry::Runtime(RuntimeError::Thrown(thrown)) => match thrown.cause.as_deref() {
            Some(cause) => Some(ChainEntry::Runtime(cause)),
            None => thrown.core.as_deref().and_then(core_cause),
        },
        ChainEntry::Runtime(RuntimeError::Cancelled(_)) => None,
        ChainEntry::Core(core) => core_cause(core),
        ChainEntry::Other(other) => other.source().map(entry_of_cause),
    }
}

fn error_chain(error: &RuntimeError) -> Vec<ChainEntry<'_>> {
    let mut chain = Vec::new();
    let mut current = Some(ChainEntry::Runtime(error));
    let mut depth = 0;
    while depth < 8 {
        let Some(entry) = current else { break };
        chain.push(entry);
        current = next_entry(entry);
        depth += 1;
    }
    chain
}

fn workflow_failure_kind(error: &RuntimeError) -> WorkflowFailureKind {
    for entry in error_chain(error) {
        let record = entry_record(entry);
        if let Some(core_type) = record.core_type {
            match core_type {
                CoreErrorType::ModelContextExceeded => return WorkflowFailureKind::ModelContext,
                CoreErrorType::ModelRateLimited => return WorkflowFailureKind::RateLimit,
                CoreErrorType::ModelTimeout => return WorkflowFailureKind::Timeout,
                CoreErrorType::PermissionDenied | CoreErrorType::PermissionTimeout => {
                    return WorkflowFailureKind::Permission;
                }
                CoreErrorType::ToolExecutionFailed
                | CoreErrorType::ToolTimeout
                | CoreErrorType::ToolMaxCalls => return WorkflowFailureKind::Tool,
                CoreErrorType::ConfigurationError => return WorkflowFailureKind::Configuration,
                CoreErrorType::TurnCancelled => return WorkflowFailureKind::Cancelled,
                _ => {}
            }
        }
        let combined = format!(
            "{} {} {}",
            record.code.to_lowercase(),
            record.type_.to_lowercase(),
            record.reason.to_lowercase()
        );
        if combined.contains("rate") {
            return WorkflowFailureKind::RateLimit;
        }
        if combined.contains("timeout") {
            return WorkflowFailureKind::Timeout;
        }
        if combined.contains("context") {
            return WorkflowFailureKind::ModelContext;
        }
        if combined.contains("auth") || combined.contains("not_configured") {
            return WorkflowFailureKind::Auth;
        }
        if combined.contains("permission") {
            return WorkflowFailureKind::Permission;
        }
        if combined.contains("tool") {
            return WorkflowFailureKind::Tool;
        }
        if combined.contains("network") || combined.contains("proxy") || combined.contains("tls") {
            return WorkflowFailureKind::Network;
        }
        if combined.contains("provider") || combined.contains("model_request_failed") {
            return WorkflowFailureKind::Provider;
        }
    }
    WorkflowFailureKind::Unknown
}

fn workflow_failure_code(error: &RuntimeError) -> Option<String> {
    for entry in error_chain(error) {
        let record = entry_record(entry);
        // `rawStringValue(record.code || record.type)`.
        let code = if record.code.is_empty() {
            record.type_
        } else {
            record.code
        };
        if !code.is_empty() {
            return Some(code.to_string());
        }
    }
    None
}

fn workflow_failure_retryable(kind: WorkflowFailureKind, error: &RuntimeError) -> bool {
    if kind == WorkflowFailureKind::Auth
        || kind == WorkflowFailureKind::Cancelled
        || kind == WorkflowFailureKind::Configuration
    {
        return false;
    }
    for entry in error_chain(error) {
        let record = entry_record(entry);
        if let Some(retryable) = record.retryable {
            return retryable;
        }
        if let Some(retryable) = record
            .context
            .and_then(|context| context.get("retryable"))
            .and_then(Value::as_bool)
        {
            return retryable;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::runtime::types::ThrownError;
    use zc_contracts::errors::index::{CreateCoreErrorOptions, create_core_error};

    fn core_of(spec: &Value) -> CoreError {
        let type_: CoreErrorType = serde_json::from_value(spec["core"].clone()).expect("core type");
        create_core_error(
            type_,
            spec["message"].as_str().expect("message"),
            Some(CreateCoreErrorOptions {
                cause: spec.get("cause").map(cause_of),
                context: spec.get("context").and_then(Value::as_object).cloned(),
                retryable: spec.get("retryable").and_then(Value::as_bool),
                ..Default::default()
            }),
        )
    }

    fn cause_of(spec: &Value) -> Arc<dyn Error + Send + Sync> {
        if spec.get("core").is_some() {
            Arc::new(core_of(spec))
        } else {
            Arc::new(thrown_of(spec))
        }
    }

    /// The value the probe's `build(spec)` throws.
    fn thrown_of(spec: &Value) -> RuntimeError {
        if let Some(reason) = spec.get("cancelled") {
            return RuntimeError::Cancelled(CancelReason::Other(
                reason.as_str().expect("reason").to_string(),
            ));
        }
        if spec.get("core").is_some() {
            return RuntimeError::from(core_of(spec));
        }
        RuntimeError::Thrown(ThrownError {
            name: spec["name"].as_str().expect("name").to_string(),
            message: spec["message"].as_str().expect("message").to_string(),
            code: spec.get("code").and_then(Value::as_str).map(str::to_string),
            cause: spec.get("cause").map(|cause| Box::new(thrown_of(cause))),
            context: spec
                .get("context")
                .and_then(Value::as_object)
                .cloned()
                .map(Box::new),
            ..ThrownError::default()
        })
    }

    /// Rows of `lanes/t19/failures_probe.ts`.
    #[test]
    fn failures_match_the_original() {
        let rows = include_str!("../../../../../lanes/t19/failures_probe.out");
        let empty = include_str!("../../../../../lanes/t19/prompts_probe.out")
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).expect("row"))
            .find(|row| row[0] == "snapshot" && row[1] == "empty")
            .expect("empty snapshot")[2]
            .clone();
        let mut activities: Vec<(String, WorkflowActivitySnapshot)> = Vec::new();
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let got = match row[0].as_str() {
                Some("activity") => {
                    activities.push((
                        row[1].as_str().expect("name").to_string(),
                        serde_json::from_value(row[2].clone()).expect("activity"),
                    ));
                    continue;
                }
                Some("failure") => {
                    let activity = row[3].as_str().map(|name| {
                        &activities
                            .iter()
                            .find(|(entry, _)| entry == name)
                            .expect("activity row")
                            .1
                    });
                    let message = format!("msg {}", row[1].as_str().expect("case"));
                    serde_json::to_value(workflow_failure_from_error(
                        &thrown_of(&row[2]),
                        &message,
                        activity,
                    ))
                    .expect("serializes")
                }
                Some("actions") => {
                    let failure: WorkflowFailure =
                        serde_json::from_value(row[2].clone()).expect("failure");
                    serde_json::to_value(workflow_recovery_actions(&failure)).expect("serializes")
                }
                Some("latest") => {
                    let mut snapshot = empty.clone();
                    for (key, value) in row[2].as_object().expect("keys") {
                        snapshot[key] = value.clone();
                    }
                    let snapshot: ExpertWorkflowRunSnapshot =
                        serde_json::from_value(snapshot).expect("snapshot");
                    serde_json::to_value(latest_workflow_activity(&snapshot)).expect("serializes")
                }
                _ => panic!("unknown row {line}"),
            };
            let expected = &row[row.as_array().expect("row").len() - 1];
            if row[0] == "actions" {
                // The literal's key order (`action, label, ...scoped`) is not the struct's schema
                // order: compared as values (STATUS.md, Deviations).
                assert_eq!(&got, expected, "{line}");
                replayed += 1;
                continue;
            }
            assert_eq!(
                zc_json::stringify::to_string(&got),
                zc_json::stringify::to_string(expected),
                "{line}"
            );
            replayed += 1;
        }
        assert_eq!(replayed, 57);
    }
}
