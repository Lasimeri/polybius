//! Port of `apps/zcode-cli/packages/core/src/tool/handlers/create-workflow-graph-bounds.ts` (366 lines).
//!
//! The bounded projection of the analyzer's graphs onto the `create_workflow` display graph:
//! analyzer graphs in, contract shape out; no I/O, no memo, no port. The step layer is only the
//! site table, the participant layer (cards plus hand-off edges) comes from the analyzer's
//! hand-off projection (bounded and forwarded here), the phase layer is the control-flow graph's
//! phase quotient, reduced here (folding in create_workflow_graph_fold.rs).
//!
//! Differences: the analyzer's string unions `kind` and `repeat` of a step become the contract
//! enums; a value outside the contract (the analyzer never emits one) reads as `ask` for `kind`
//! and as absent for `repeat`.

use std::collections::HashSet;

use zc_contracts::tools::contract::True;
use zc_contracts::tools::create_workflow::{
    CREATE_WORKFLOW_GRAPH_MAX_HANDOFF_TYPES, CREATE_WORKFLOW_GRAPH_MAX_HANDOFFS,
    CREATE_WORKFLOW_GRAPH_MAX_HOLES, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS,
    CREATE_WORKFLOW_GRAPH_MAX_LANES, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS,
    CREATE_WORKFLOW_GRAPH_MAX_PARTICIPANTS, CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES,
    CREATE_WORKFLOW_GRAPH_MAX_PHASES, CREATE_WORKFLOW_GRAPH_MAX_STEPS,
    CreateWorkflowCausalityGraph, CreateWorkflowEdge, CreateWorkflowHandoff, CreateWorkflowHole,
    CreateWorkflowLane, CreateWorkflowNamePattern, CreateWorkflowParticipant,
    CreateWorkflowParticipantMember, CreateWorkflowPhase, CreateWorkflowStep,
    CreateWorkflowStepKind, CreateWorkflowStepRepeat, CreateWorkflowStream,
};
use zc_dwf::index::{
    CausalityGraph, ControlFlowGraph, FLOW_ABORT, FLOW_ENTRY, FLOW_SINK, FlowPhase, HandoffGraph,
    NamePattern, UNPHASED,
};

use crate::tool::handlers::create_workflow_graph_fold::{RawEdge, fold_phase_edges};

/// `boundCausalityGraph(graph, flow?, handoff?)`. The display does not pass through the tool
/// result budget, so the graph is bounded here. The sets reference each other, so the order is
/// fixed: steps first (source order, the head kept), then the lanes they reference, then edges
/// and sink filtered by the surviving steps. Referential integrity beats retention.
pub fn bound_causality_graph(
    graph: &CausalityGraph,
    flow: Option<&ControlFlowGraph>,
    handoff: Option<&HandoffGraph>,
) -> CreateWorkflowCausalityGraph {
    let mut truncated = graph.steps.len() > CREATE_WORKFLOW_GRAPH_MAX_STEPS;
    let head_steps = &graph.steps[..graph.steps.len().min(CREATE_WORKFLOW_GRAPH_MAX_STEPS)];

    // 1. Lanes: only the ones the surviving steps stand in, in the graph's lane order.
    let mut wanted_lanes: HashSet<&str> = HashSet::new();
    for step in head_steps {
        wanted_lanes.insert(step.lane.as_str());
        for lane in step.lanes.iter().flatten() {
            wanted_lanes.insert(lane.as_str());
        }
    }
    let lane_list: Vec<_> = graph
        .lanes
        .iter()
        .filter(|lane| wanted_lanes.contains(lane.id.as_str()))
        .collect();
    truncated = truncated || lane_list.len() > CREATE_WORKFLOW_GRAPH_MAX_LANES;
    let kept_lanes = &lane_list[..lane_list.len().min(CREATE_WORKFLOW_GRAPH_MAX_LANES)];
    let lane_ids: HashSet<&str> = kept_lanes.iter().map(|lane| lane.id.as_str()).collect();

    // 2. A step whose own lane got dropped has nowhere to sit; a may-set narrows instead.
    let steps: Vec<_> = head_steps
        .iter()
        .filter(|step| lane_ids.contains(step.lane.as_str()))
        .collect();
    truncated = truncated || steps.len() < head_steps.len();
    let step_ids: HashSet<&str> = steps.iter().map(|step| step.id.as_str()).collect();

    // 3. Participants and hand-offs (the analyzer's projection, already reduced and in stack
    //    order).
    let no_participants = Vec::new();
    let handoff_participants = handoff.map_or(&no_participants, |graph| &graph.participants);
    let mut participant_list: Vec<CreateWorkflowParticipant> = Vec::new();
    for participant in handoff_participants {
        if !lane_ids.contains(participant.lane.as_str()) {
            continue;
        }
        let member_steps: Vec<&String> = participant
            .steps
            .iter()
            .filter(|id| step_ids.contains(id.as_str()))
            .collect();
        if member_steps.is_empty() {
            continue;
        }
        participant_list.push(CreateWorkflowParticipant {
            id: bound_graph_text(&participant.id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            phase: bound_graph_text(&participant.phase, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            lane: bound_graph_text(&participant.lane, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            steps: member_steps
                .iter()
                .take(CREATE_WORKFLOW_GRAPH_MAX_STEPS)
                .map(|id| bound_graph_text(id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS))
                .collect(),
            member: participant
                .member
                .map(|member| CreateWorkflowParticipantMember {
                    index: member.index,
                    of: member.of,
                }),
            many: (participant.many == Some(true)).then_some(True),
        });
    }
    truncated = truncated || participant_list.len() < handoff_participants.len();
    truncated = truncated || participant_list.len() > CREATE_WORKFLOW_GRAPH_MAX_PARTICIPANTS;
    participant_list.truncate(CREATE_WORKFLOW_GRAPH_MAX_PARTICIPANTS);
    let participants = participant_list;
    let participant_ids: HashSet<&str> = participants
        .iter()
        .map(|participant| participant.id.as_str())
        .collect();
    let no_handoffs = Vec::new();
    let handoff_edges = handoff.map_or(&no_handoffs, |graph| &graph.handoffs);
    let mut handoff_list: Vec<CreateWorkflowHandoff> = handoff_edges
        .iter()
        .filter(|edge| {
            participant_ids.contains(edge.from.as_str())
                && participant_ids.contains(edge.to.as_str())
        })
        .map(|edge| {
            let types: Vec<String> = edge
                .types
                .iter()
                .flatten()
                .take(CREATE_WORKFLOW_GRAPH_MAX_HANDOFF_TYPES)
                .map(|type_| bound_graph_text(type_, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS))
                .filter(|type_| !type_.is_empty())
                .collect();
            CreateWorkflowHandoff {
                from: bound_graph_text(&edge.from, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                to: bound_graph_text(&edge.to, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                back: (edge.back == Some(true)).then_some(True),
                types: (!types.is_empty()).then_some(types),
            }
        })
        .collect();
    truncated = truncated || handoff_list.len() < handoff_edges.len();
    truncated = truncated || handoff_list.len() > CREATE_WORKFLOW_GRAPH_MAX_HANDOFFS;
    handoff_list.truncate(CREATE_WORKFLOW_GRAPH_MAX_HANDOFFS);
    let handoffs = handoff_list;

    let sink: Vec<String> = graph
        .sink
        .iter()
        .flat_map(|sink| sink.fed_by.iter())
        .filter(|id| step_ids.contains(id.as_str()))
        .take(CREATE_WORKFLOW_GRAPH_MAX_STEPS)
        .map(|id| bound_graph_text(id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS))
        .collect();

    // 4. Phases: all-or-nothing, from the CONTROL-FLOW projection.
    let declared_phases: Option<&Vec<FlowPhase>> = flow.and_then(|flow| flow.phases.as_ref());
    let phase_ids: HashSet<&str> = declared_phases
        .into_iter()
        .flatten()
        .map(|phase| phase.id.as_str())
        .collect();
    let mut raw_phase_edges: Vec<RawEdge> = Vec::new();
    let mut exit_set: HashSet<&str> = HashSet::new();
    for edge in flow
        .and_then(|flow| flow.phase_edges.as_ref())
        .into_iter()
        .flatten()
    {
        if edge.from == FLOW_ENTRY || edge.from == FLOW_ABORT || edge.to == FLOW_ABORT {
            continue;
        }
        if !phase_ids.contains(edge.from.as_str()) {
            continue;
        }
        if edge.to == FLOW_SINK {
            exit_set.insert(edge.from.as_str());
            continue;
        }
        if !phase_ids.contains(edge.to.as_str()) {
            continue;
        }
        raw_phase_edges.push(RawEdge {
            back: edge.kind == "loop",
            from: edge.from.clone(),
            to: edge.to.clone(),
        });
    }
    let phase_edges: Vec<CreateWorkflowEdge> = fold_phase_edges(&raw_phase_edges)
        .into_iter()
        .map(|edge| CreateWorkflowEdge {
            from: bound_graph_text(&edge.from, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            to: bound_graph_text(&edge.to, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            back: edge.back.then_some(True),
        })
        .collect();
    let phase_streams = bound_phase_streams(graph, declared_phases, &phase_ids);
    // The edge bounds govern what is emitted, so they are judged AFTER the reduction.
    let phase_vocabulary_dropped = declared_phases.is_some_and(|declared| {
        declared.len() > CREATE_WORKFLOW_GRAPH_MAX_PHASES
            || phase_edges.len() > CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES
            || phase_streams.len() > CREATE_WORKFLOW_GRAPH_MAX_PHASE_EDGES
    });
    truncated = truncated || phase_vocabulary_dropped;
    let emit_phases = declared_phases.is_some() && !phase_vocabulary_dropped;

    let bound_phases: Vec<CreateWorkflowPhase> = declared_phases
        .into_iter()
        .flatten()
        .map(|phase| {
            // The synthetic `unphased` has no name; an empty name reads as nameless too.
            let name = phase
                .name
                .as_deref()
                .filter(|name| !name.is_empty())
                .map(|name| bound_graph_text(name, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS));
            // `alongside`: the other phases still running when this one is entered. References
            // to unlisted phases and to itself drop, deduplicated in order, bounded like the
            // phase table. Not folded or reduced: a node fact, not an edge.
            let mut alongside: Vec<String> = Vec::new();
            let mut alongside_seen: HashSet<&str> = HashSet::new();
            for id in phase.alongside.iter().flatten() {
                if *id == phase.id
                    || !phase_ids.contains(id.as_str())
                    || alongside_seen.contains(id.as_str())
                {
                    continue;
                }
                if alongside.len() >= CREATE_WORKFLOW_GRAPH_MAX_PHASES {
                    break;
                }
                alongside_seen.insert(id.as_str());
                alongside.push(bound_graph_text(id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS));
            }
            // A phase written by a fill carries the hole id; when the control-flow phase table
            // has no mark, the causality graph's phase of the same id answers.
            let causality_fill = graph
                .phases
                .iter()
                .flatten()
                .find(|candidate| candidate.id == phase.id)
                .and_then(|candidate| candidate.fill.as_deref());
            CreateWorkflowPhase {
                id: bound_graph_text(&phase.id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                name,
                line: phase.loc.map(|loc| loc.line),
                column: phase.loc.map(|loc| loc.column),
                alongside: (!alongside.is_empty()).then_some(alongside),
                fill: fill_mark(&[phase.fill.as_deref(), causality_fill]),
            }
        })
        .collect();
    let exits: Vec<String> = declared_phases
        .into_iter()
        .flatten()
        .filter(|phase| exit_set.contains(phase.id.as_str()))
        .map(|phase| bound_graph_text(&phase.id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS))
        .collect();

    let bound_lanes: Vec<CreateWorkflowLane> = kept_lanes
        .iter()
        .map(|lane| {
            // An empty name (agent("")) would break the contract's min(1): read as nameless.
            let name = lane
                .name
                .as_deref()
                .filter(|name| !name.is_empty())
                .map(|name| bound_graph_text(name, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS));
            CreateWorkflowLane {
                id: bound_graph_text(&lane.id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                name,
                name_pattern: bound_name_pattern(lane.name_pattern.as_ref()),
                line: lane.loc.map(|loc| loc.line),
                column: lane.loc.map(|loc| loc.column),
            }
        })
        .collect();

    let bound_steps: Vec<CreateWorkflowStep> = steps
        .iter()
        .map(|step| {
            let lanes: Vec<String> = step
                .lanes
                .iter()
                .flatten()
                .filter(|lane| lane_ids.contains(lane.as_str()))
                .cloned()
                .collect();
            // An ask label from a script literal may be empty; the contract wants min(1): the
            // step id stands in.
            let label = if step.label.is_empty() {
                step.id.clone()
            } else {
                bound_graph_text(&step.label, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS)
            };
            CreateWorkflowStep {
                id: bound_graph_text(&step.id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                kind: serde_json::from_value(serde_json::Value::String(step.kind.clone()))
                    .unwrap_or(CreateWorkflowStepKind::Ask),
                label,
                label_pattern: bound_name_pattern(step.label_pattern.as_ref()),
                line: Some(step.loc.line),
                column: Some(step.loc.column),
                lane: bound_graph_text(&step.lane, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
                lanes: (lanes.len() > 1).then_some(lanes),
                // The correlation key of a may-set copy: outside referential integrity.
                source: step
                    .source
                    .as_deref()
                    .map(|source| bound_graph_text(source, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS)),
                // Dropped with the vocabulary, and when it names an unlisted phase.
                phase: step
                    .phase
                    .as_deref()
                    .filter(|phase| emit_phases && phase_ids.contains(phase))
                    .map(|phase| bound_graph_text(phase, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS)),
                repeat: step.repeat.as_ref().and_then(|repeat| {
                    serde_json::from_value::<CreateWorkflowStepRepeat>(serde_json::Value::String(
                        repeat.clone(),
                    ))
                    .ok()
                }),
                fill: fill_mark(&[step.fill.as_deref()]),
            }
        })
        .collect();

    // A card's phase follows the step rule: vocabulary dropped or phase unlisted -> `unphased`.
    let bound_participants: Vec<CreateWorkflowParticipant> = participants
        .iter()
        .map(|participant| {
            if emit_phases && phase_ids.contains(participant.phase.as_str()) {
                participant.clone()
            } else {
                CreateWorkflowParticipant {
                    phase: UNPHASED.to_owned(),
                    ..participant.clone()
                }
            }
        })
        .collect();

    // 5. Open holes: source order, capped like the phase table.
    let open_holes = flow
        .and_then(|flow| flow.holes.as_deref())
        .unwrap_or_default();
    truncated = truncated || open_holes.len() > CREATE_WORKFLOW_GRAPH_MAX_HOLES;
    let holes: Vec<CreateWorkflowHole> = open_holes
        .iter()
        .take(CREATE_WORKFLOW_GRAPH_MAX_HOLES)
        .map(|hole| CreateWorkflowHole {
            site_id: bound_graph_text(&hole.site_id, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            name: if hole.name.is_empty() {
                hole.site_id.clone()
            } else {
                bound_graph_text(&hole.name, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS)
            },
            type_: if hole.type_.is_empty() {
                "unknown".to_owned()
            } else {
                bound_graph_text(&hole.type_, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS)
            },
            phase: hole
                .phase
                .as_deref()
                .filter(|phase| emit_phases && phase_ids.contains(phase))
                .map(|phase| bound_graph_text(phase, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS)),
            tail: (hole.tail == Some(true)).then_some(True),
        })
        .collect();

    CreateWorkflowCausalityGraph {
        steps: bound_steps,
        lanes: bound_lanes,
        participants: bound_participants,
        handoffs,
        phases: emit_phases.then_some(bound_phases),
        phase_edges: emit_phases.then_some(phase_edges),
        phase_streams: (emit_phases && !phase_streams.is_empty()).then_some(phase_streams),
        exits: emit_phases.then_some(exits),
        sink: (!sink.is_empty()).then_some(sink),
        holes: (!holes.is_empty()).then_some(holes),
        truncated: truncated.then_some(true),
    }
}

/// Step 6, phase streams: the causality quotient's `data` edges whose two ends are mutually
/// `alongside` (two live strands can only pass data through a shared container: a channel).
/// Referential integrity, the alongside filter and deduplication only; no reduction, and not
/// merged into the phase edges. The caller judges the bound together with the edges.
fn bound_phase_streams(
    graph: &CausalityGraph,
    declared_phases: Option<&Vec<FlowPhase>>,
    phase_ids: &HashSet<&str>,
) -> Vec<CreateWorkflowStream> {
    let mut alongside: HashSet<String> = HashSet::new();
    for phase in declared_phases.into_iter().flatten() {
        for id in phase.alongside.iter().flatten() {
            alongside.insert(format!("{}>{}", phase.id, id));
            alongside.insert(format!("{}>{}", id, phase.id));
        }
    }
    let mut streams: Vec<CreateWorkflowStream> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for edge in graph.phase_edges.iter().flatten() {
        if edge.kind != "data" || edge.from == edge.to {
            continue;
        }
        if !phase_ids.contains(edge.from.as_str()) || !phase_ids.contains(edge.to.as_str()) {
            continue;
        }
        let key = format!("{}>{}", edge.from, edge.to);
        if !alongside.contains(&key) || seen.contains(&key) {
            continue;
        }
        seen.insert(key);
        streams.push(CreateWorkflowStream {
            from: bound_graph_text(&edge.from, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
            to: bound_graph_text(&edge.to, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS),
        });
    }
    streams
}

/// `fillMark(...nodes)`: the first candidate with a non-empty `fill` answers.
fn fill_mark(fills: &[Option<&str>]) -> Option<String> {
    fills
        .iter()
        .flatten()
        .find(|fill| !fill.is_empty())
        .map(|fill| bound_graph_text(fill, CREATE_WORKFLOW_GRAPH_MAX_ID_CHARS))
}

/// `boundGraphText(value, maxChars)`: the first `max_chars` UTF-16 code units; a bound that
/// falls after a high surrogate drops the half character.
fn bound_graph_text(value: &str, max_chars: usize) -> String {
    let mut units = 0usize;
    let mut end = 0usize;
    for (index, character) in value.char_indices() {
        let width = character.len_utf16();
        if units + width > max_chars {
            break;
        }
        units += width;
        end = index + character.len_utf8();
    }
    value[..end].to_owned()
}

/// `boundNamePattern(pattern)`: both affixes bounded; absent when neither survives.
fn bound_name_pattern(pattern: Option<&NamePattern>) -> Option<CreateWorkflowNamePattern> {
    let pattern = pattern?;
    let bound = |affix: &Option<String>| -> String {
        affix
            .as_deref()
            .filter(|affix| !affix.is_empty())
            .map(|affix| bound_graph_text(affix, CREATE_WORKFLOW_GRAPH_MAX_NAME_CHARS))
            .unwrap_or_default()
    };
    let head = bound(&pattern.head);
    let tail = bound(&pattern.tail);
    if head.is_empty() && tail.is_empty() {
        return None;
    }
    Some(CreateWorkflowNamePattern {
        head: (!head.is_empty()).then_some(head),
        tail: (!tail.is_empty()).then_some(tail),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use zc_dwf::index::ANALYZE_PROBE_GRAPHS;

    fn bounded(index: usize) -> String {
        let (_, causality, flow, handoff) = ANALYZE_PROBE_GRAPHS[index];
        let causality: CausalityGraph = serde_json::from_str(causality).expect("causality");
        let flow: ControlFlowGraph = serde_json::from_str(flow).expect("flow");
        let handoff: HandoffGraph = serde_json::from_str(handoff).expect("handoff");
        serde_json::to_string(&bound_causality_graph(
            &causality,
            Some(&flow),
            Some(&handoff),
        ))
        .expect("encodes")
    }

    // Expected JSON: the original boundCausalityGraph on the same analyzer answers
    // (lanes/t14/graph_bounds_probe.ts, 2026-12-09).
    #[test]
    fn the_phases_script_bounds_like_the_original() {
        assert_eq!(bounded(0), PROBE_PHASES);
    }

    #[test]
    fn the_fanout_script_bounds_like_the_original() {
        assert_eq!(bounded(1), PROBE_FANOUT);
    }

    #[test]
    fn graph_text_bounds_count_utf16_units_and_drop_a_split_pair() {
        assert_eq!(bound_graph_text("ab\u{1F600}c", 3), "ab");
        assert_eq!(bound_graph_text("ab\u{1F600}c", 4), "ab\u{1F600}");
    }

    const PROBE_PHASES: &str = r#"{"steps":[{"id":"ask#1","kind":"ask","label":"a","line":3,"column":19,"lane":"actor#1","phase":"phase#1"},{"id":"ask#2","kind":"ask","label":"b","line":6,"column":19,"lane":"actor#2","phase":"phase#2"},{"id":"hole#ee171321","kind":"hole","label":"decide","line":7,"column":17,"lane":"main","phase":"phase#2"}],"lanes":[{"id":"main"},{"id":"actor#1","name":"planner","line":2,"column":11},{"id":"actor#2","name":"builder","line":5,"column":11}],"participants":[{"id":"phase#1:actor#1","phase":"phase#1","lane":"actor#1","steps":["ask#1"]},{"id":"phase#2:actor#2","phase":"phase#2","lane":"actor#2","steps":["ask#2"]},{"id":"phase#2:main","phase":"phase#2","lane":"main","steps":["hole#ee171321"]}],"handoffs":[{"from":"phase#2:actor#2","to":"phase#2:main","types":["string"]}],"phases":[{"id":"phase#1","name":"plan","line":1,"column":1},{"id":"phase#2","name":"build","line":4,"column":1},{"id":"hole#ee171321","name":"decide","line":7,"column":17}],"phaseEdges":[{"from":"phase#1","to":"phase#2"},{"from":"phase#2","to":"hole#ee171321"}],"exits":["hole#ee171321"],"sink":["hole#ee171321"],"holes":[{"siteId":"hole#ee171321","name":"decide","type":"string","phase":"phase#2"}]}"#;
    const PROBE_FANOUT: &str = r#"{"steps":[{"id":"world-read#1","kind":"world-read","label":"glob *.ts","line":2,"column":27,"lane":"workspace","phase":"phase#1"},{"id":"ask#1","kind":"ask","label":"ask","line":4,"column":57,"lane":"actor#1","phase":"phase#2","repeat":"stack"}],"lanes":[{"id":"workspace"},{"id":"actor#1","line":4,"column":49}],"participants":[{"id":"phase#1:workspace","phase":"phase#1","lane":"workspace","steps":["world-read#1"]},{"id":"phase#2:actor#1","phase":"phase#2","lane":"actor#1","steps":["ask#1"],"many":true}],"handoffs":[],"phases":[{"id":"phase#1","name":"split","line":1,"column":1},{"id":"phase#2","name":"work","line":3,"column":1}],"phaseEdges":[{"from":"phase#1","to":"phase#2"}],"exits":["phase#2"],"sink":["ask#1"]}"#;
}
