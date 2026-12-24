//! Port of `apps/zcode-cli/packages/tui/src/app-workflow-card.tsx`: the live card of a
//! `CreateWorkflow` call.
//!
//! The tool's own row is a snapshot of an event, and the tool returns as soon as the run is
//! launched: its row is `completed` while the run still goes. The card therefore reads the mirror
//! when it is drawn, and its status is the run's.
//!
//! Difference: the element tree is a [`WorkflowRunCardRows`], which [`workflow_run_card_node`] draws:
//! a transparent column over the full width with an empty row above.

use zc_i18n::types::{
    TuiCopy, TuiTranscriptWorkflowActorRowInput, TuiTranscriptWorkflowCollapsedInput,
    TuiTranscriptWorkflowCopy, TuiTranscriptWorkflowUsageInput,
};
use zc_shared::zcode_protocol_v4::workflow_runs::{
    WorkflowRunActor, WorkflowRunActorStatus, WorkflowRunStatus, WorkflowRunStopReason,
};
use zc_term::node::{Edges, Node};

use crate::app_components::text_node;
use crate::app_terminal_width::truncate_display;
use crate::app_workflow_mirror::TuiWorkflowCard;
use crate::theme::PaletteColor;

const CARD_DETAIL_INDENT: &str = "  ";
const CARD_LOG_INDENT: &str = "    ";
/// `MAX_ACTOR_ROWS`.
pub const MAX_ACTOR_ROWS: usize = 6;
const MAX_RESULT_PREVIEW_WIDTH: usize = 200;
const MIN_CARD_DETAIL_WIDTH: usize = 20;
/// The `terminalWidth` of a component that is given none.
pub const DEFAULT_TERMINAL_WIDTH: usize = 100;

/// A row of the card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowCardRow {
    /// The text, cut to the width.
    pub text: String,
    /// Its colour.
    pub fg: PaletteColor,
}

/// The rows of a card, top to bottom: the folded line, then the details when it is unfolded.
pub type WorkflowRunCardRows = Vec<WorkflowCardRow>;

/// `ACTOR_ROW_RANK`: running, waiting, completed.
fn actor_row_rank(status: WorkflowRunActorStatus) -> usize {
    match status {
        WorkflowRunActorStatus::Running => 0,
        WorkflowRunActorStatus::Waiting => 1,
        WorkflowRunActorStatus::Completed => 2,
    }
}

/// `actorRowsForCard`: at most `limit` actors, those at work first, each group in the order of the
/// protocol. The first six born have often all finished in a wide run: cutting the list there would
/// hide everyone who still works.
pub fn actor_rows_for_card(actors: &[WorkflowRunActor], limit: usize) -> Vec<&WorkflowRunActor> {
    let mut rows: Vec<&WorkflowRunActor> = actors.iter().collect();
    rows.sort_by_key(|actor| actor_row_rank(actor.status));
    rows.truncate(limit);
    rows
}

/// `WorkflowRunCardView`.
pub fn workflow_run_card_view(
    card: &TuiWorkflowCard,
    copy: &TuiCopy,
    expanded: bool,
    terminal_width: usize,
) -> WorkflowRunCardRows {
    let workflow_copy = &copy.transcript.workflow;
    let collapsed_line = (workflow_copy.collapsed)(&TuiTranscriptWorkflowCollapsedInput {
        // Only the server knows a label; without one the run's id stands, never a made-up name.
        label: card.label.as_deref().unwrap_or(&card.run_id),
        status: &workflow_status_label(card.status, workflow_copy, card.stop_reason),
        nodes_settled: count_i64(card.nodes_settled),
        nodes_total: count_i64(card.nodes_total),
    });
    let hint = if expanded {
        workflow_copy.collapse_hint
    } else {
        workflow_copy.expand_hint
    };
    let mut rows = vec![WorkflowCardRow {
        text: truncate_display(&format!("{collapsed_line}  [{hint}]"), terminal_width),
        fg: color_for_workflow_status(card.status),
    }];
    if expanded {
        let width = terminal_width.saturating_sub(CARD_DETAIL_INDENT.len());
        expanded_detail_rows(
            card,
            workflow_copy,
            width.max(MIN_CARD_DETAIL_WIDTH),
            &mut rows,
        );
    }
    rows
}

/// The element tree of a card: its rows under each other, each wrapped by words over the full width,
/// with one free row above.
pub fn workflow_run_card_node(rows: &[WorkflowCardRow]) -> Node {
    let rows = rows.iter().map(|row| text_node(&row.text, row.fg));
    let mut margin = Edges::NONE;
    margin.top = 1;
    Node::column(rows.collect()).padding(margin)
}

fn expanded_detail_rows(
    card: &TuiWorkflowCard,
    copy: &TuiTranscriptWorkflowCopy,
    width: usize,
    rows: &mut WorkflowRunCardRows,
) {
    let mut row = |indent: &str, text: &str, fg: PaletteColor| {
        rows.push(WorkflowCardRow {
            text: truncate_display(&format!("{indent}{text}"), width),
            fg,
        });
    };
    let muted = PaletteColor::Muted;
    if let Some(usage) = &card.usage {
        let usage = (copy.usage)(&TuiTranscriptWorkflowUsageInput {
            spent_tokens: count_i64(usage.spent_tokens),
        });
        row(CARD_DETAIL_INDENT, &usage, muted);
    }
    if !card.actors.is_empty() {
        row(CARD_DETAIL_INDENT, copy.actors, muted);
        for actor in actor_rows_for_card(&card.actors, MAX_ACTOR_ROWS) {
            let unnamed = format!("{}#{}", actor.site_id, actor.ordinal);
            let text = (copy.actor_row)(&TuiTranscriptWorkflowActorRowInput {
                name: actor.name.as_deref().unwrap_or(&unnamed),
                status: actor.status.as_str(),
            });
            row(CARD_LOG_INDENT, &text, muted);
        }
    }
    if !card.log_tail.is_empty() {
        row(CARD_DETAIL_INDENT, copy.log, muted);
        for line in &card.log_tail {
            row(CARD_LOG_INDENT, line, muted);
        }
    }
    if let Some(preview) = &card.result_preview {
        let result = (copy.result)(&truncate_display(preview, MAX_RESULT_PREVIEW_WIDTH));
        row(CARD_DETAIL_INDENT, &result, muted);
    }
    if let Some(error) = &card.error {
        row(
            CARD_DETAIL_INDENT,
            &(copy.error)(error),
            PaletteColor::Danger,
        );
    }
    if card.truncated == Some(true) {
        row(CARD_DETAIL_INDENT, copy.truncated, muted);
    }
}

fn count_i64(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// `workflowStatusLabel`: a stopped run says why: `stopped (model error)`.
fn workflow_status_label(
    status: WorkflowRunStatus,
    copy: &TuiTranscriptWorkflowCopy,
    stop_reason: Option<WorkflowRunStopReason>,
) -> String {
    let reasons = &copy.stop_reason;
    match status {
        WorkflowRunStatus::Running => copy.status.running.to_string(),
        WorkflowRunStatus::Completed => copy.status.completed.to_string(),
        WorkflowRunStatus::Errored => copy.status.errored.to_string(),
        WorkflowRunStatus::Pending => copy.status.pending.to_string(),
        WorkflowRunStatus::Stopped => {
            let reason = match stop_reason {
                None => return copy.status.stopped.to_string(),
                Some(WorkflowRunStopReason::User) => reasons.user,
                Some(WorkflowRunStopReason::Model) => reasons.model,
                Some(WorkflowRunStopReason::Provider) => reasons.provider,
                Some(WorkflowRunStopReason::Interrupted) => reasons.interrupted,
                Some(WorkflowRunStopReason::Superseded) => reasons.superseded,
            };
            format!("{} ({reason})", copy.status.stopped)
        }
    }
}

/// `colorForWorkflowStatus`: a script's failure is a danger; a stopped run can go on.
fn color_for_workflow_status(status: WorkflowRunStatus) -> PaletteColor {
    match status {
        WorkflowRunStatus::Completed => PaletteColor::Success,
        WorkflowRunStatus::Errored => PaletteColor::Danger,
        WorkflowRunStatus::Running => PaletteColor::Accent,
        WorkflowRunStatus::Stopped => PaletteColor::Muted,
        WorkflowRunStatus::Pending => PaletteColor::Warning,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;
    use crate::app_effort_command::tests::components_record;
    use crate::app_locale::default_tui_copy;
    use crate::app_startup::tests::ComparedScreens;
    use crate::app_subagent_view::tests::{transcript_host_node, transcript_messages};
    use crate::app_thought_components::ThoughtTranscriptPartViews;
    use crate::app_tool_components::ToolDiffViews;
    use crate::app_view::transcript_part_node;

    /// A recorded card.
    pub(crate) fn recorded_card(value: &Value) -> TuiWorkflowCard {
        let text = |name: &str| value[name].as_str().map(str::to_string);
        // The older record holds no `nodesUsed`; no card shows it.
        let usage = value.get("usage").map(|usage| {
            let mut usage = usage.clone();
            usage["nodesUsed"] = json!(0);
            serde_json::from_value(usage).unwrap()
        });
        TuiWorkflowCard {
            run_id: text("runId").unwrap(),
            status: serde_json::from_value(value["status"].clone()).unwrap(),
            stop_reason: serde_json::from_value(value["stopReason"].clone()).unwrap(),
            nodes_settled: value["nodesSettled"].as_u64().unwrap(),
            nodes_total: value["nodesTotal"].as_u64().unwrap(),
            label: text("label"),
            resumable: None,
            usage,
            actors: serde_json::from_value(value["actors"].clone()).unwrap(),
            log_tail: serde_json::from_value(value["logTail"].clone()).unwrap(),
            error: text("error"),
            result_preview: text("resultPreview"),
            truncated: value["truncated"].as_bool(),
        }
    }

    #[test]
    fn the_actors_at_work_come_first_as_recorded() {
        assert_eq!(
            components_record("actorRowsConstant"),
            [json!(MAX_ACTOR_ROWS)]
        );
        // The crew of the probe, as its longest card holds it.
        let cards = components_record("workflowCard");
        let crew = recorded_card(&cards.last().unwrap()["card"]).actors;
        assert_eq!(crew.len(), 8);
        let rows = components_record("actorRows");
        assert_eq!(rows.len(), 16);
        for row in rows {
            let count = row["count"].as_u64().unwrap() as usize;
            let limit = row["limit"]
                .as_u64()
                .map_or(MAX_ACTOR_ROWS, |limit| limit as usize);
            let found: Vec<&str> = actor_rows_for_card(&crew[..count], limit)
                .iter()
                .map(|actor| actor.site_id.as_str())
                .collect();
            assert_eq!(json!(found), row["rows"], "{row}");
        }
    }

    /// Every row and colour of lanes/t18/workflow_frames_probe.out: `ContentPane` alone with cards in
    /// the place of calls, folded and unfolded, `SubagentView` with the same calls and no card, the
    /// recorded element trees alone, and the actors of the older rows. The rows of the pinned count
    /// differ in the thumb of the scroll bar alone, and only by what the box showed before.
    #[test]
    fn cards_are_drawn_as_recorded() {
        let (thoughts, diffs) = (
            ThoughtTranscriptPartViews::default(),
            ToolDiffViews::default(),
        );
        let trees = components_record("workflowCard");
        let crew = &trees.last().unwrap()["card"]["actors"];
        let (mut hosts, mut alone) = (ComparedScreens::default(), ComparedScreens::default());
        let (mut lines, mut cases) = ([0; 4], 0);
        for line in include_str!("../../../lanes/t18/workflow_frames_probe.out").lines() {
            let (kind, case) = line.split_once('\t').unwrap();
            let mut case: Value = serde_json::from_str(case).unwrap();
            let size = |name: &str| u16::try_from(case[name].as_u64().unwrap()).unwrap();
            let size = (size("width"), size("height"));
            let stages = case["stages"].as_array().unwrap().clone();
            let [stage] = &stages[..] else {
                panic!("one stage");
            };
            let kinds = ["pane", "subagent", "tree", "actors"];
            lines[kinds.iter().position(|one| *one == kind).unwrap()] += 1;
            if kind == "tree" {
                for at in case["at"].as_array().unwrap() {
                    let row = &trees[at.as_u64().unwrap() as usize];
                    let rows = workflow_run_card_view(
                        &recorded_card(&row["card"]),
                        default_tui_copy(),
                        row["expanded"] == json!(true),
                        usize::from(size.0),
                    );
                    let node = Node::column(vec![workflow_run_card_node(&rows)]);
                    alone.compare(&format!("tree {at}"), &node, size, stage);
                    cases += 1;
                }
                continue;
            }
            if kind == "actors" {
                // The probe's own card of these actors, in the place of one call.
                let count = case["count"].as_u64().unwrap() as usize;
                let actors = &crew.as_array().unwrap()[..count];
                case["key"] = json!(format!("{count} actors"));
                case["messages"] = json!([{"role": "agent", "content": "", "parts": [{
                    "type": "tool", "toolCallId": "c1", "toolName": "CreateWorkflow",
                    "status": "completed", "detailLines": []
                }]}]);
                case["cards"] = json!({"c1": {
                    "runId": "run-1", "status": "running", "nodesSettled": 1, "nodesTotal": 3,
                    "usage": {"spentTokens": 12345}, "actors": actors, "logTail": []
                }});
                case["expanded"] = json!(["run-1"]);
            }
            let host = if kind == "actors" { "pane" } else { kind };
            let messages = transcript_messages(host, &case);
            let node = transcript_host_node(host, &case, &messages, &mut |part| {
                transcript_part_node(part, default_tui_copy(), &thoughts, &diffs)
            });
            let at = format!("{kind} {} {} {size:?}", case["key"], case["expanded"]);
            hosts.compare(&at, &node, size, stage);
        }
        assert_eq!((lines, cases), ([176, 6, 56, 3], 99));
        // Where a word is cut after a wide character the original loses a column (the same as the
        // twelve texts of `rows_broken_at_marks_are_as_recorded` in `zc_term`).
        let narrow = "pane \"everything, long\" [\"run-1\"] (9, 60), ";
        let cut = hosts.other.iter().filter_map(|one| {
            let place = one.strip_prefix(narrow)?;
            place.split([':', ' ']).next()
        });
        assert_eq!(cut.collect::<Vec<_>>(), ["34", "35", "36", "36"]);
        let (count, first) = hosts.unequal();
        assert_eq!((hosts.counts, count), ((185, 185, 15284), 4), "{first}");
        assert_eq!((hosts.thumbs, hosts.bars, hosts.thumb_cells), (57, 3, 6));
        let (count, first) = alone.unequal();
        assert_eq!((alone.counts, count), ((99, 99, 4300), 0), "{first}");
        assert_eq!((alone.thumbs, alone.bars), (0, 0));
    }

    #[test]
    fn the_card_draws_the_recorded_rows() {
        let rows = components_record("workflowCard");
        assert_eq!(rows.len(), 99);
        for row in rows {
            let width = row["terminalWidth"].as_u64();
            let view = workflow_run_card_view(
                &recorded_card(&row["card"]),
                default_tui_copy(),
                row["expanded"] == json!(true),
                width.map_or(DEFAULT_TERMINAL_WIDTH, |width| width as usize),
            );
            let texts: Vec<Value> = view
                .iter()
                .map(|one| json!(["text", {"style": {"fg": one.fg.hex()}}, [one.text]]))
                .collect();
            let style = json!({
                "backgroundColor": "transparent", "flexDirection": "column", "marginTop": 1,
                "width": "100%"
            });
            let tree = json!([["box", {"style": style}, texts]]);
            assert_eq!(
                tree, row["tree"],
                "{} {}",
                row["card"], row["terminalWidth"]
            );
        }
    }
}
