//! Port of `apps/zcode-cli/packages/core/src/workflow/scheduler/collection-planner.ts` (393 lines).
//!
//! A rejection is a [`RuntimeError`] (a store's [`PortError`] converts as the runtime converts
//! it). `plannerSnapshot`, which the `onChildSessionStarted` callback reassigns while the
//! planner runs, is shared through a mutex. `throwIfAborted` throws the signal's reason (every
//! reason of a `CancelToken` is an `Error` in the original's terms): `RuntimeError::Cancelled`.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};
use zc_contracts::tracing::tracer::{
    CreateChildTraceContextOptions, TraceContext, create_child_trace_context,
};
use zc_contracts::workflow::index::{
    WorkflowActivityKind, WorkflowActivitySnapshot, WorkflowArtifact, WorkflowEventType,
    WorkflowGraphCollectionStatus, WorkflowNodeStatus, WorkflowRunSnapshot,
};
use zc_rt::CancelToken;

use super::collection_events::{emit_expansion_events, exhaust_collection};
use super::collection_runtime::WorkflowCollectionPlannerRuntime;
use super::events::EmitEventOptions;
use super::graph::{
    add_artifact, collection_frontier, collection_node_ids_for_graph, compact_workflow_payload,
    graph_collections, is_collection_in_phase, node_by_id, normalize_collection,
    update_graph_collection, upsert_activity,
};
use super::planner_expansion::apply_planner_expansion;
use super::prompts::{build_default_planner_prompt, safe_artifact_name};
use super::types::{
    ChildSessionStartedSink, SchedulerCollection, WorkflowGraphSchedulerChildSessionStartedEvent,
    WorkflowGraphSchedulerPlannerInput, WorkflowGraphSchedulerRunOptions,
};
use crate::runtime::types::RuntimeError;

/// The result of [`check_collection_planners`].
#[derive(Debug, Clone, PartialEq)]
pub struct CheckCollectionPlannersResult {
    pub added_node_ids: Vec<String>,
    pub planners_ran: usize,
    pub snapshot: WorkflowRunSnapshot,
}

fn object(entries: Vec<(&str, Value)>) -> Map<String, Value> {
    entries
        .into_iter()
        .map(|(key, value)| (key.to_string(), value))
        .collect()
}

fn as_patch(collection: &SchedulerCollection) -> Map<String, Value> {
    match serde_json::to_value(collection) {
        Ok(Value::Object(map)) => map,
        _ => Map::new(),
    }
}

pub fn check_collection_planners(
    snapshot: &WorkflowRunSnapshot,
    executable_node_ids: &HashSet<String>,
    options: &WorkflowGraphSchedulerRunOptions,
    runtime: &WorkflowCollectionPlannerRuntime,
) -> Result<CheckCollectionPlannersResult, RuntimeError> {
    if runtime.planner_runner.is_none() {
        return Ok(CheckCollectionPlannersResult {
            added_node_ids: Vec::new(),
            planners_ran: 0,
            snapshot: snapshot.clone(),
        });
    }

    let mut next_snapshot = snapshot.clone();
    let mut added_node_ids: Vec<String> = Vec::new();
    let mut planners_ran = 0usize;

    for collection in graph_collections(&next_snapshot.graph) {
        throw_if_aborted(options.abort_signal.as_ref())?;
        if collection.explorable != Some(true)
            || !is_collection_in_phase(
                &collection,
                &next_snapshot.graph,
                executable_node_ids,
                &options.phase,
            )
        {
            continue;
        }

        let collection_node_ids = collection_node_ids_for_graph(&collection, &next_snapshot.graph);
        let frontier = collection_frontier(&next_snapshot.graph, &collection);
        let completed_node_ids: Vec<String> = collection_node_ids
            .iter()
            .filter(|node_id| {
                node_by_id(&next_snapshot.graph, node_id).map(|node| node.status)
                    == Some(WorkflowNodeStatus::Completed)
            })
            .cloned()
            .collect();
        let analyzed = collection.analyzed_node_ids.clone().unwrap_or_default();
        let unseen_completions: Vec<String> = completed_node_ids
            .into_iter()
            .filter(|node_id| !analyzed.contains(node_id))
            .collect();

        if !unseen_completions.is_empty() {
            let patch = object(vec![(
                "lastCompletionAt",
                json!(runtime.event_log.timestamp()),
            )]);
            next_snapshot = update_graph_collection(
                &next_snapshot,
                &collection.collection_id,
                &patch,
                &runtime.event_log.timestamp(),
            );
        }

        let latest_collection = graph_collections(&next_snapshot.graph)
            .into_iter()
            .find(|item| item.collection_id == collection.collection_id)
            .unwrap_or_else(|| collection.clone());
        if latest_collection.exhausted == Some(true)
            || latest_collection.status == Some(WorkflowGraphCollectionStatus::Exhausted)
        {
            continue;
        }

        let active_patch = object(vec![("status", json!("active"))]);
        let should_defer_initial_expansion = frontier > 0
            && latest_collection.planner_runs.unwrap_or(0) == 0
            && latest_collection
                .analyzed_node_ids
                .as_ref()
                .is_none_or(Vec::is_empty)
            && unseen_completions.is_empty();
        if should_defer_initial_expansion {
            next_snapshot = update_graph_collection(
                &next_snapshot,
                &latest_collection.collection_id,
                &active_patch,
                &runtime.event_log.timestamp(),
            );
            continue;
        }

        let frontier_target = latest_collection
            .frontier_target
            .unwrap_or(next_snapshot.strategy.executor.frontier_target);
        if i64::try_from(frontier).unwrap_or(i64::MAX) >= frontier_target
            && unseen_completions.is_empty()
        {
            next_snapshot = update_graph_collection(
                &next_snapshot,
                &latest_collection.collection_id,
                &active_patch,
                &runtime.event_log.timestamp(),
            );
            continue;
        }

        if latest_collection.planner_runs.unwrap_or(0)
            >= next_snapshot.strategy.executor.max_planner_runs
        {
            next_snapshot = exhaust_collection(
                &next_snapshot,
                &latest_collection,
                options,
                runtime,
                object(vec![("reason", json!("max_planner_runs"))]),
            )?;
            continue;
        }

        if latest_collection.error_count.unwrap_or(0)
            >= next_snapshot.strategy.executor.max_consecutive_errors
        {
            next_snapshot = exhaust_collection(
                &next_snapshot,
                &latest_collection,
                options,
                runtime,
                object(vec![("reason", json!("planner_error_threshold"))]),
            )?;
            continue;
        }

        let (added, snapshot_after) = run_collection_planner(
            &next_snapshot,
            &latest_collection,
            &unseen_completions,
            options,
            runtime,
        )?;
        next_snapshot = snapshot_after;
        added_node_ids.extend(added);
        planners_ran += 1;
    }

    Ok(CheckCollectionPlannersResult {
        added_node_ids,
        planners_ran,
        snapshot: next_snapshot,
    })
}

fn run_collection_planner(
    snapshot: &WorkflowRunSnapshot,
    collection: &SchedulerCollection,
    unseen_completions: &[String],
    options: &WorkflowGraphSchedulerRunOptions,
    runtime: &WorkflowCollectionPlannerRuntime,
) -> Result<(Vec<String>, WorkflowRunSnapshot), RuntimeError> {
    let Some(planner_runner) = runtime.planner_runner.clone() else {
        return Ok((Vec::new(), snapshot.clone()));
    };

    let activity_id = (runtime.create_activity_id)();
    let started_at = runtime.event_log.timestamp();
    let planner_runs = collection.planner_runs.unwrap_or(0) + 1;
    let input_artifact_paths: Vec<String> = snapshot
        .artifacts
        .iter()
        .map(|artifact| artifact.path.clone())
        .collect();
    let trace_context: Option<TraceContext> = options.trace_context.as_ref().map(|parent| {
        create_child_trace_context(
            parent,
            CreateChildTraceContextOptions {
                attributes: Some(object(vec![
                    ("workflowActivityId", json!(activity_id)),
                    ("workflowCollectionId", json!(collection.collection_id)),
                    ("workflowKind", json!(snapshot.kind)),
                    ("workflowPhase", json!(options.phase)),
                    ("workflowRunId", json!(snapshot.run_id)),
                ])),
                session_id: parent.session_id.clone(),
                ..CreateChildTraceContextOptions::default()
            },
        )
    });
    let mut active = collection.clone();
    active.planner_runs = Some(planner_runs);
    active.status = Some(WorkflowGraphCollectionStatus::Active);
    let active_collection = normalize_collection(&active);
    let active_snapshot = upsert_activity(
        &update_graph_collection(
            snapshot,
            &collection.collection_id,
            &as_patch(&active_collection),
            &runtime.event_log.timestamp(),
        ),
        &WorkflowActivitySnapshot {
            activity_id: activity_id.clone(),
            artifact_path: None,
            completed_at: None,
            error: None,
            input_artifact_paths: input_artifact_paths.clone(),
            kind: WorkflowActivityKind::PlannerAgent,
            model: None,
            node_id: None,
            output_artifact_paths: Vec::new(),
            parent_session_id: options.parent_session_id.clone(),
            phase: options.phase.clone(),
            session_id: None,
            started_at: started_at.clone(),
            status: WorkflowNodeStatus::Active,
            trace_id: trace_context.as_ref().map(|trace| trace.trace_id.clone()),
            turn_id: None,
        },
        &runtime.event_log.timestamp(),
    );
    let signal = options.abort_signal.as_ref();
    (runtime.write_snapshot)(&active_snapshot, signal)?;
    runtime
        .event_log
        .append_collection_record(&active_snapshot, &active_collection, signal)?;
    runtime.event_log.emit_event(
        &active_snapshot,
        WorkflowEventType::PlannerStarted,
        EmitEventOptions {
            message: Some(format!(
                "Planner started for collection: {}",
                collection.collection_id
            )),
            payload: Some(object(vec![
                ("collectionId", json!(collection.collection_id)),
                (
                    "frontier",
                    json!(collection_frontier(
                        &active_snapshot.graph,
                        &active_collection
                    )),
                ),
                ("plannerRuns", json!(planner_runs)),
                ("unseenCompletions", json!(unseen_completions)),
            ])),
            phase: Some(options.phase.clone()),
            signal: options.abort_signal.clone(),
            ..EmitEventOptions::default()
        },
    )?;
    let planner_snapshot = Arc::new(Mutex::new(active_snapshot.clone()));
    let current_planner_snapshot =
        |shared: &Arc<Mutex<WorkflowRunSnapshot>>| -> WorkflowRunSnapshot {
            shared
                .lock()
                .map(|s| s.clone())
                .unwrap_or_else(|p| p.into_inner().clone())
        };

    let attempt = (|| -> Result<(Vec<String>, WorkflowRunSnapshot), RuntimeError> {
        let on_child_session_started: ChildSessionStartedSink = {
            let shared = planner_snapshot.clone();
            let runtime = runtime.clone();
            let activity_id = activity_id.clone();
            let collection_id = collection.collection_id.clone();
            let phase = options.phase.clone();
            let abort_signal = options.abort_signal.clone();
            Arc::new(
                move |event: &WorkflowGraphSchedulerChildSessionStartedEvent| -> Result<(), RuntimeError> {
                    let current = shared
                        .lock()
                        .map(|s| s.clone())
                        .unwrap_or_else(|p| p.into_inner().clone());
                    let Some(current_activity) = current
                        .activities
                        .iter()
                        .find(|activity| activity.activity_id == activity_id)
                        .cloned()
                    else {
                        return Ok(());
                    };
                    if current_activity.status != WorkflowNodeStatus::Active {
                        return Ok(());
                    }
                    let mut linked = current_activity.clone();
                    if let Some(model) = event.model.clone().filter(|m| !m.is_empty()) {
                        linked.model = Some(model);
                    }
                    linked.session_id = Some(event.session_id.clone());
                    linked.trace_id = event.trace_id.clone().or(current_activity.trace_id.clone());
                    linked.turn_id = event.turn_id.clone().or(current_activity.turn_id.clone());
                    let next = upsert_activity(&current, &linked, &runtime.event_log.timestamp());
                    match shared.lock() {
                        Ok(mut guard) => *guard = next.clone(),
                        Err(poisoned) => *poisoned.into_inner() = next.clone(),
                    }
                    (runtime.write_snapshot)(&next, abort_signal.as_ref())?;
                    runtime.event_log.emit_event(
                        &next,
                        WorkflowEventType::WorkflowSessionLinked,
                        EmitEventOptions {
                            message: Some(format!(
                                "Workflow session linked: {}",
                                event.session_id
                            )),
                            payload: Some(compact_workflow_payload(vec![
                                ("activityId", Some(json!(activity_id))),
                                ("collectionId", Some(json!(collection_id))),
                                ("model", event.model.clone().map(Value::String)),
                                ("sessionId", Some(json!(event.session_id))),
                                ("traceId", event.trace_id.clone().map(Value::String)),
                                ("turnId", event.turn_id.clone().map(Value::String)),
                            ])),
                            phase: Some(phase.clone()),
                            signal: abort_signal.clone(),
                            ..EmitEventOptions::default()
                        },
                    )?;
                    Ok(())
                },
            )
        };
        let before_run = current_planner_snapshot(&planner_snapshot);
        let planner_result = planner_runner.run(WorkflowGraphSchedulerPlannerInput {
            abort_signal: options.abort_signal.clone(),
            activity_id: activity_id.clone(),
            collection: active_collection.clone(),
            cwd: options.cwd.clone(),
            graph: active_snapshot.graph.clone(),
            on_child_session_started: Some(on_child_session_started),
            on_event: options.on_event.clone(),
            parent_session_id: options.parent_session_id.clone(),
            phase: options.phase.clone(),
            prompt: build_default_planner_prompt(
                &active_snapshot,
                &active_collection,
                &options.phase,
            ),
            run_id: before_run.run_id.clone(),
            snapshot: before_run.clone(),
            task: before_run.task.clone(),
            trace_context: trace_context.clone(),
        })?;
        let planner_snapshot_now = current_planner_snapshot(&planner_snapshot);
        let artifact = (runtime.write_artifact)(
            &planner_snapshot_now.run_id,
            &format!(
                "{}/planners/{}-{}.md",
                options
                    .artifact_directory
                    .as_deref()
                    .unwrap_or("artifacts/exec"),
                safe_artifact_name(&collection.collection_id),
                planner_runs
            ),
            &planner_result.response,
            signal,
        )?;
        let expanded = apply_planner_expansion(
            &planner_snapshot_now,
            &active_collection,
            &planner_result,
            unseen_completions,
            &runtime.event_log.timestamp(),
        )?;
        let completed_snapshot = upsert_activity(
            &add_artifact(
                &expanded.snapshot,
                &WorkflowArtifact {
                    content_type: "text/markdown".to_string(),
                    created_at: runtime.event_log.timestamp(),
                    label: format!("Planner {}", collection.collection_id),
                    path: artifact.relative_path.clone(),
                    phase: Some(options.phase.clone()),
                },
                &runtime.event_log.timestamp(),
            ),
            &WorkflowActivitySnapshot {
                activity_id: activity_id.clone(),
                artifact_path: Some(artifact.relative_path.clone()),
                completed_at: Some(runtime.event_log.timestamp()),
                error: None,
                input_artifact_paths: input_artifact_paths.clone(),
                kind: WorkflowActivityKind::PlannerAgent,
                model: planner_result.model.clone().filter(|m| !m.is_empty()),
                node_id: None,
                output_artifact_paths: vec![artifact.relative_path.clone()],
                parent_session_id: options.parent_session_id.clone(),
                phase: options.phase.clone(),
                session_id: Some(planner_result.session_id.clone()),
                started_at: started_at.clone(),
                status: WorkflowNodeStatus::Completed,
                trace_id: planner_result
                    .trace_id
                    .clone()
                    .or_else(|| trace_context.as_ref().map(|trace| trace.trace_id.clone())),
                turn_id: planner_result.turn_id.clone(),
            },
            &runtime.event_log.timestamp(),
        );
        (runtime.write_snapshot)(&completed_snapshot, signal)?;
        runtime.event_log.append_expansion_records(
            &completed_snapshot,
            &expanded,
            &options.phase,
            signal,
        )?;
        runtime.event_log.emit_event(
            &completed_snapshot,
            WorkflowEventType::PlannerCompleted,
            EmitEventOptions {
                message: Some(format!(
                    "Planner completed for collection: {}",
                    collection.collection_id
                )),
                payload: Some(object(vec![
                    ("collectionId", json!(collection.collection_id)),
                    ("edgeCount", json!(expanded.added_edges.len())),
                    ("nodeCount", json!(expanded.added_nodes.len())),
                ])),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
        emit_expansion_events(
            &completed_snapshot,
            &expanded,
            &collection.collection_id,
            options,
            runtime,
        )?;
        Ok((
            expanded
                .added_nodes
                .iter()
                .map(|node| node.id.clone())
                .collect(),
            completed_snapshot,
        ))
    })();

    let error = match attempt {
        Ok(done) => return Ok(done),
        Err(error) => error,
    };
    if options
        .abort_signal
        .as_ref()
        .is_some_and(CancelToken::is_cancelled)
    {
        return Err(error);
    }
    let planner_snapshot = current_planner_snapshot(&planner_snapshot);
    let error_message = error.message();
    let error_count = active_collection.error_count.unwrap_or(0) + 1;
    let current_activity = planner_snapshot
        .activities
        .iter()
        .find(|activity| activity.activity_id == activity_id)
        .cloned();
    let exhausted = error_count >= planner_snapshot.strategy.executor.max_consecutive_errors;
    let mut failed_collection = active_collection.clone();
    failed_collection.error_count = Some(error_count);
    failed_collection.exhausted = Some(exhausted);
    failed_collection.status = Some(if exhausted {
        WorkflowGraphCollectionStatus::Exhausted
    } else {
        WorkflowGraphCollectionStatus::Draining
    });
    let truthy = |value: Option<&String>| value.filter(|text| !text.is_empty()).cloned();
    let failed_snapshot = upsert_activity(
        &update_graph_collection(
            &planner_snapshot,
            &collection.collection_id,
            &as_patch(&failed_collection),
            &runtime.event_log.timestamp(),
        ),
        &WorkflowActivitySnapshot {
            activity_id: activity_id.clone(),
            artifact_path: None,
            completed_at: Some(runtime.event_log.timestamp()),
            error: Some(error_message.clone()),
            input_artifact_paths,
            kind: WorkflowActivityKind::PlannerAgent,
            model: truthy(current_activity.as_ref().and_then(|a| a.model.as_ref())),
            node_id: None,
            output_artifact_paths: Vec::new(),
            parent_session_id: options.parent_session_id.clone(),
            phase: options.phase.clone(),
            session_id: truthy(
                current_activity
                    .as_ref()
                    .and_then(|a| a.session_id.as_ref()),
            ),
            started_at,
            status: WorkflowNodeStatus::Failed,
            trace_id: current_activity
                .as_ref()
                .and_then(|a| a.trace_id.clone())
                .or_else(|| trace_context.as_ref().map(|trace| trace.trace_id.clone())),
            turn_id: truthy(current_activity.as_ref().and_then(|a| a.turn_id.as_ref())),
        },
        &runtime.event_log.timestamp(),
    );
    (runtime.write_snapshot)(&failed_snapshot, signal)?;
    runtime
        .event_log
        .append_collection_record(&failed_snapshot, &failed_collection, signal)?;
    runtime.event_log.emit_event(
        &failed_snapshot,
        WorkflowEventType::PlannerFailed,
        EmitEventOptions {
            message: Some(error_message),
            payload: Some(object(vec![
                ("collectionId", json!(collection.collection_id)),
                ("errorCount", json!(error_count)),
                ("exhausted", json!(exhausted)),
            ])),
            phase: Some(options.phase.clone()),
            signal: options.abort_signal.clone(),
            ..EmitEventOptions::default()
        },
    )?;
    if exhausted {
        runtime.event_log.emit_event(
            &failed_snapshot,
            WorkflowEventType::CollectionExhausted,
            EmitEventOptions {
                message: Some(format!(
                    "Collection exhausted: {}",
                    collection.collection_id
                )),
                payload: Some(object(vec![
                    ("collectionId", json!(collection.collection_id)),
                    ("reason", json!("planner_error_threshold")),
                ])),
                phase: Some(options.phase.clone()),
                signal: options.abort_signal.clone(),
                ..EmitEventOptions::default()
            },
        )?;
    }
    Ok((Vec::new(), failed_snapshot))
}

/// `throwIfAborted(signal)`.
fn throw_if_aborted(signal: Option<&CancelToken>) -> Result<(), RuntimeError> {
    match signal.and_then(CancelToken::reason) {
        Some(reason) => Err(RuntimeError::Cancelled(reason)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use zc_contracts::workflow::index::{WorkflowGraphPlannerResult, WorkflowWrittenFile};
    use zc_rt::CancelReason;

    use super::*;
    use crate::workflow::scheduler::events::WorkflowSchedulerEventLog;
    use crate::workflow::scheduler::prompts::tests::snapshot_over;
    use crate::workflow::scheduler::types::{
        WorkflowGraphSchedulerActivityInput, WorkflowGraphSchedulerActivityResult,
        WorkflowGraphSchedulerDeps, WorkflowGraphSchedulerPlannerRunResult,
        WorkflowGraphSchedulerPlannerRunner, WorkflowGraphSchedulerRunner,
    };

    type Calls = Arc<Mutex<Vec<Value>>>;

    fn push(calls: &Calls, value: Value) {
        calls.lock().expect("calls").push(value);
    }

    /// `brief(snapshot)` of the probe.
    fn brief(s: &WorkflowRunSnapshot) -> Map<String, Value> {
        let activities: Vec<Value> = s
            .activities
            .iter()
            .map(|a| {
                json!([
                    a.activity_id,
                    a.status,
                    a.session_id,
                    a.model,
                    a.trace_id,
                    a.turn_id,
                    a.error,
                    a.artifact_path
                ])
            })
            .collect();
        let collections: Vec<Value> = s
            .graph
            .collections
            .as_deref()
            .unwrap_or(&[])
            .iter()
            .map(|c| {
                json!([
                    c.collection_id,
                    c.status,
                    c.planner_runs,
                    c.error_count,
                    c.exhausted,
                    c.analyzed_node_ids,
                    c.node_ids,
                    c.last_completion_at,
                    c.last_graph_change_at
                ])
            })
            .collect();
        object(vec![
            ("activities", json!(activities)),
            ("collections", json!(collections)),
            ("updatedAt", json!(s.updated_at)),
        ])
    }

    struct Unused;
    impl WorkflowGraphSchedulerRunner for Unused {
        fn run(
            &self,
            _: WorkflowGraphSchedulerActivityInput,
        ) -> Result<WorkflowGraphSchedulerActivityResult, RuntimeError> {
            Err(RuntimeError::new("unused"))
        }
    }

    struct ScriptedPlanner {
        calls: Calls,
        script: Mutex<VecDeque<Value>>,
    }

    impl WorkflowGraphSchedulerPlannerRunner for ScriptedPlanner {
        fn run(
            &self,
            input: WorkflowGraphSchedulerPlannerInput,
        ) -> Result<WorkflowGraphSchedulerPlannerRunResult, RuntimeError> {
            push(
                &self.calls,
                json!(["planner", {
                    "activityId": input.activity_id,
                    "collectionId": input.collection.collection_id,
                    "phase": input.phase,
                    "runId": input.run_id,
                    "promptLength": input.prompt.encode_utf16().count(),
                }]),
            );
            let step = self
                .script
                .lock()
                .expect("script")
                .pop_front()
                .unwrap_or_else(|| json!({ "throw": "script exhausted" }));
            if let Some(session) = step.get("session") {
                let event = WorkflowGraphSchedulerChildSessionStartedEvent {
                    model: session["model"].as_str().map(str::to_string),
                    session_id: session["sessionId"]
                        .as_str()
                        .expect("sessionId")
                        .to_string(),
                    trace_id: session["traceId"].as_str().map(str::to_string),
                    turn_id: session["turnId"].as_str().map(str::to_string),
                };
                (input.on_child_session_started.as_ref().expect("sink"))(&event)?;
            }
            if let Some(message) = step.get("throw").and_then(Value::as_str) {
                return Err(RuntimeError::new(message));
            }
            let result = &step["result"];
            let parsed: WorkflowGraphPlannerResult =
                serde_json::from_value(result.clone()).expect("planner result");
            let text = |key: &str| result.get(key).and_then(Value::as_str).map(str::to_string);
            Ok(WorkflowGraphSchedulerPlannerRunResult {
                result: parsed,
                model: text("model"),
                response: format!("planner response {}", input.activity_id),
                session_id: text("sessionId").unwrap_or_else(|| "ps-1".to_string()),
                trace_id: text("traceId"),
                turn_id: text("turnId"),
            })
        }
    }

    /// Rows of `lanes/t19/collection_planner_probe.ts`: the store, planner and event calls in
    /// order and the result, compared as JSON values.
    #[test]
    fn collection_planner_matches_the_original() {
        let rows = include_str!("../../../../../lanes/t19/collection_planner_probe.out");
        let mut replayed = 0;
        for line in rows.lines() {
            let row: Value = serde_json::from_str(line).expect("probe row is JSON");
            let input = &row[1];
            let calls: Calls = Arc::new(Mutex::new(Vec::new()));
            let tick = Arc::new(Mutex::new(0i64));
            let ids = Arc::new(Mutex::new(0u32));
            let base_ms = zc_json::date::parse_iso("2026-06-01T00:00:00.000Z").expect("date");
            let deps = WorkflowGraphSchedulerDeps {
                append_event: {
                    let calls = calls.clone();
                    Arc::new(move |event, _| {
                        push(&calls, json!(["event", event]));
                        Ok(())
                    })
                },
                append_graph_record: {
                    let calls = calls.clone();
                    Arc::new(move |_, record, _| {
                        push(&calls, json!(["record", record]));
                        Ok(())
                    })
                },
                create_activity_id: {
                    let ids = ids.clone();
                    Arc::new(move || {
                        let mut ids = ids.lock().expect("ids");
                        *ids += 1;
                        format!("act-{}", *ids)
                    })
                },
                now: Arc::new(move || {
                    let mut tick = tick.lock().expect("tick");
                    let now = base_ms + 1000 * *tick;
                    *tick += 1;
                    now
                }),
                on_workflow_event: None,
                planner_runner: None,
                runner: Arc::new(Unused),
                write_artifact: {
                    let calls = calls.clone();
                    Arc::new(move |_, relative_path, content, _| {
                        push(&calls, json!(["writeArtifact", relative_path, content]));
                        Ok(WorkflowWrittenFile {
                            path: format!("/abs/{relative_path}"),
                            relative_path: relative_path.to_string(),
                        })
                    })
                },
                write_snapshot: {
                    let calls = calls.clone();
                    Arc::new(move |snapshot, _| {
                        push(&calls, json!(["writeSnapshot", brief(snapshot)]));
                        Ok(())
                    })
                },
            };
            let planner_runner: Option<Arc<dyn WorkflowGraphSchedulerPlannerRunner>> =
                input["planner"].as_array().map(|script| {
                    Arc::new(ScriptedPlanner {
                        calls: calls.clone(),
                        script: Mutex::new(script.iter().cloned().collect()),
                    }) as Arc<dyn WorkflowGraphSchedulerPlannerRunner>
                });
            let runtime = WorkflowCollectionPlannerRuntime {
                create_activity_id: deps.create_activity_id.clone(),
                event_log: WorkflowSchedulerEventLog::new(&deps),
                planner_runner,
                write_artifact: deps.write_artifact.clone(),
                write_snapshot: deps.write_snapshot.clone(),
            };
            let mut snapshot = snapshot_over(&input["over"]);
            if let Some(executor) = input.get("executor").and_then(Value::as_object) {
                let mut strategy = serde_json::to_value(&snapshot.strategy).expect("strategy");
                for (key, value) in executor {
                    strategy["executor"][key] = value.clone();
                }
                snapshot.strategy = serde_json::from_value(strategy).expect("strategy");
            }
            let token = CancelToken::new();
            if input["abort"] == json!(true) {
                token.cancel(CancelReason::Other("stop now".to_string()));
            }
            let options = WorkflowGraphSchedulerRunOptions {
                abort_signal: Some(token),
                artifact_directory: None,
                build_prompt: None,
                cwd: "/work/repo".to_string(),
                executable_node_ids: None,
                on_event: None,
                parent_session_id: Some("parent-1".to_string()),
                phase: "exec".to_string(),
                snapshot: snapshot.clone(),
                trace_context: (input["trace"] == json!(true)).then(|| {
                    serde_json::from_value(
                        json!({ "traceId": "trace-9", "spanId": "span-1", "sessionId": "sess-9" }),
                    )
                    .expect("trace")
                }),
            };
            let executable: HashSet<String> =
                serde_json::from_value(input["ids"].clone()).expect("ids");
            let result = match check_collection_planners(&snapshot, &executable, &options, &runtime)
            {
                Ok(done) => {
                    let mut summary = brief(&done.snapshot);
                    summary.insert(
                        "artifacts".to_string(),
                        json!(
                            done.snapshot
                                .artifacts
                                .iter()
                                .map(|a| a.path.clone())
                                .collect::<Vec<_>>()
                        ),
                    );
                    summary.insert(
                        "nodes".to_string(),
                        json!(
                            done.snapshot
                                .graph
                                .nodes
                                .iter()
                                .map(|n| n.id.clone())
                                .collect::<Vec<_>>()
                        ),
                    );
                    summary.insert(
                        "edges".to_string(),
                        json!(
                            done.snapshot
                                .graph
                                .edges
                                .iter()
                                .map(|e| format!("{}->{}", e.from, e.to))
                                .collect::<Vec<_>>()
                        ),
                    );
                    json!({
                        "addedNodeIds": done.added_node_ids,
                        "plannersRan": done.planners_ran,
                        "snapshot": summary,
                    })
                }
                Err(error) => json!({ "error": error.message() }),
            };
            let got_calls = Value::Array(calls.lock().expect("calls").clone());
            assert_eq!(got_calls, row[2], "calls of {}", row[0]);
            assert_eq!(result, row[3], "result of {}", row[0]);
            replayed += 1;
        }
        assert_eq!(replayed, 12);
    }
}
