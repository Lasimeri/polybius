//! Port of `apps/zcode-cli/packages/core/src/tool/executor/workflow-artifact.ts` (103 lines):
//! the serialization rule of a workflow run's artifact, shared by two places in core: the
//! `<result>` of the completion notification (background-tasks.ts) and `resultText` on the
//! runtime task entry (background-task-registry.ts, the only source of TaskOutput).
//!
//! The implementation moved to the contracts (`interfaces/dynamic-workflow-run.port.ts`, the
//! same seam as `boundDynamicWorkflowRunEventPayload`) because it gained a third consumer:
//! bootstrap's v4 projection computes `workflowRuns.reports[].preview` (the Results area of the
//! detail page) with the same rule. Bootstrap cannot import core's internal modules, and a copy
//! of the rule is how "the same value looks different in the notification and in the panel"
//! starts. A re-export stays here so the two import sites in core do not move.
//!
//! Differences: lengths and cuts are JavaScript UTF-16 units (`zc_json::utf16`); the anonymous
//! return shape of the manifest section is named [`WorkflowReportsManifestSection`].

use serde_json::Value;

pub use zc_contracts::interfaces::dynamic_workflow_run_port::serialize_workflow_artifact;

/// The budget of the `<reports>` section of a completion notification: the whole section has at
/// most this many characters.
///
/// The notification has a 120k total cut, but that is the last gate: it first cuts the fields
/// at the end. A snapshot can bring 256 progressive artifacts
/// (`DYNAMIC_WORKFLOW_SNAPSHOT_MAX_REPORTS`); letting them spread would push `<result>` and
/// `<error>` out of the notification, and those two are what the model looks at first. So this
/// section carries its own budget.
const WORKFLOW_REPORTS_PREVIEW_MAX_CHARS: usize = 8_000;
/// The bound of one item. A 32KB artifact must not eat the whole budget and keep the next ten
/// out.
const WORKFLOW_REPORT_ITEM_MAX_CHARS: usize = 2_000;

/// The three facts of the `<reports>` section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowReportsNotificationSection {
    /// The real total count (not the count in the preview).
    pub count: usize,
    /// The number of items the preview gives; less than `count` means the preview is partial.
    pub shown: usize,
    /// The preview.
    pub preview: String,
}

/// `buildWorkflowReportsNotificationSection`: the report entries of the journal as the
/// `<reports>` section of a completion notification (completed / failed / cancelled alike).
///
/// The cut and the count both matter: the count is the signal that tells the main agent "the
/// preview is partial, the whole is reachable through the run id". A preview alone makes the
/// model think it saw everything; a count alone returns no artifact at all.
///
/// `total` is the run's real total (the snapshot's `reportCount`); `items` are only its first
/// entries (the snapshot cuts at 256). Absent, it falls back to `items.len()`: old snapshots do
/// not have the field, and then `items` is everything.
///
/// No items return `None`, and the caller leaves the whole section out (no empty `<reports>`).
pub fn build_workflow_reports_notification_section(
    items: Option<&[Value]>,
    total: Option<usize>,
) -> Option<WorkflowReportsNotificationSection> {
    let items = items.filter(|items| !items.is_empty())?;

    let mut lines: Vec<String> = Vec::new();
    let mut used = 0usize;
    for (index, item) in items.iter().enumerate() {
        let text = clip(
            &serialize_workflow_artifact(Some(item)).unwrap_or_default(),
            WORKFLOW_REPORT_ITEM_MAX_CHARS,
        );
        let line = format!("[{}] {text}", index + 1);
        let line_length = zc_json::utf16::len(&line);
        // At least one: one oversized artifact is more useful than "reported 11, none visible".
        if !lines.is_empty() && used + line_length + 1 > WORKFLOW_REPORTS_PREVIEW_MAX_CHARS {
            break;
        }
        lines.push(line);
        used += line_length + 1;
    }

    Some(WorkflowReportsNotificationSection {
        count: total.unwrap_or(0).max(items.len()),
        shown: lines.len(),
        preview: lines.join("\n"),
    })
}

/// What [`build_workflow_reports_manifest_section`] returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowReportsManifestSection {
    /// The real total count.
    pub count: usize,
    /// The number of previews.
    pub shown: usize,
    /// One preview per item.
    pub preview: Vec<String>,
}

/// `buildWorkflowReportsManifestSection`: the `<reports>` section of the manifest payload
/// (`WorkflowNotificationMeta.reports`). The same source and per-item serialization
/// (`serializeWorkflowArtifact`) as the notification text's section above, but it produces a
/// list of strings instead of one joined text: the GUI renders the manifest item by item as
/// numbered previews, and joining would make it split them again.
///
/// The bounds deliberately differ from the notification text's: at most 500 per item and at
/// most 8 items (kept in step with shared's `workflowNotificationMetaSchema`; exceeding them
/// makes zod reject the turnHeader row when it is stored). `count` is always the real total:
/// `count != shown` is the signal that the preview is partial and the whole is reachable through
/// the run id.
///
/// `total` means the same as for the notification section (the snapshot's `reportCount`,
/// falling back to `items.len()`).
///
/// No items return `None`, and the caller leaves the whole field out.
pub fn build_workflow_reports_manifest_section(
    items: Option<&[Value]>,
    total: Option<usize>,
) -> Option<WorkflowReportsManifestSection> {
    let items = items.filter(|items| !items.is_empty())?;

    let mut preview: Vec<String> = Vec::new();
    for item in items {
        if preview.len() >= WORKFLOW_NOTIFICATION_REPORTS_MAX_ITEMS {
            break;
        }
        preview.push(clip(
            &serialize_workflow_artifact(Some(item)).unwrap_or_default(),
            WORKFLOW_NOTIFICATION_REPORT_ITEM_MAX_CHARS,
        ));
    }
    Some(WorkflowReportsManifestSection {
        count: total.unwrap_or(0).max(items.len()),
        shown: preview.len(),
        preview,
    })
}

/// The bound of one item's preview in the manifest payload (shared schema: at most 500
/// characters).
const WORKFLOW_NOTIFICATION_REPORT_ITEM_MAX_CHARS: usize = 500;
/// How many previews the manifest payload holds at most (shared schema: at most 8).
const WORKFLOW_NOTIFICATION_REPORTS_MAX_ITEMS: usize = 8;

fn clip(text: &str, max: usize) -> String {
    if zc_json::utf16::len(text) <= max {
        text.to_string()
    } else {
        format!("{}\u{2026}", zc_json::utf16::slice(text, 0, max as i64 - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Every expected value below was printed by the original (lanes/t7/batch1_probe.ts).

    #[test]
    fn the_notification_section_serializes_clips_and_counts() {
        let items = [
            json!("short"),
            json!({"a": 1}),
            json!("z".repeat(2500)),
            json!(7),
            json!(null),
        ];
        let section =
            build_workflow_reports_notification_section(Some(&items), Some(11)).expect("a section");
        assert_eq!(section.count, 11);
        assert_eq!(section.shown, 5);
        assert_eq!(
            section.preview,
            format!(
                "[1] short\n[2] {{\n  \"a\": 1\n}}\n[3] {}\u{2026}\n[4] 7\n[5] null",
                "z".repeat(1999)
            )
        );
        assert_eq!(
            build_workflow_reports_notification_section(Some(&[json!("one")]), None),
            Some(WorkflowReportsNotificationSection {
                count: 1,
                shown: 1,
                preview: "[1] one".to_string()
            })
        );
        assert_eq!(
            build_workflow_reports_notification_section(Some(&[]), None),
            None
        );
        assert_eq!(
            build_workflow_reports_notification_section(None, Some(3)),
            None
        );
    }

    #[test]
    fn the_notification_section_keeps_its_budget_but_always_one_item() {
        let big: Vec<Value> = (0..6)
            .map(|index| json!(index.to_string().repeat(1990)))
            .collect();
        let section =
            build_workflow_reports_notification_section(Some(&big), None).expect("a section");
        assert_eq!(
            (
                section.count,
                section.shown,
                zc_json::utf16::len(&section.preview)
            ),
            (6, 4, 7979)
        );
        let huge = [json!("q".repeat(9000))];
        let section =
            build_workflow_reports_notification_section(Some(&huge), None).expect("a section");
        assert_eq!(zc_json::utf16::len(&section.preview), 2004);
    }

    #[test]
    fn the_manifest_section_holds_eight_clipped_previews() {
        let items: Vec<Value> = (0..10)
            .map(|index| {
                if index == 0 {
                    json!("w".repeat(600))
                } else {
                    json!(format!("item {index}"))
                }
            })
            .collect();
        let section =
            build_workflow_reports_manifest_section(Some(&items), Some(3)).expect("a section");
        let mut preview = vec![format!("{}\u{2026}", "w".repeat(499))];
        preview.extend((1..8).map(|index| format!("item {index}")));
        assert_eq!(
            section,
            WorkflowReportsManifestSection {
                count: 10,
                shown: 8,
                preview
            }
        );
    }
}
