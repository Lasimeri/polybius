//! Port of `packages/shared/src/zcode-protocol-v4/workflow-runs-artifacts.ts`: the user-facing
//! artifact part of the `workflowRuns` reduction.
//!
//! Split out of workflow-runs-reducer.ts (the max-lines gate), the same precedent as
//! workflow-runs-concurrency.ts: the main reduction keeps only the dispatch of the switch, and
//! the three artifact rules live here. The same discipline: pure functions, no clock, no I/O.
//!
//! Terminology: an artifact in this module is an output the script publishes for the **user**
//! through `artifact.*`. The artifact in `serializeWorkflowArtifact` (workflow-artifact.ts,
//! singular), which the main reduction calls for `resultPreview`, means **something else**: the
//! engine-internal name of "the script's top-level return value", shown to the model. The two
//! are unrelated.
//!
//! Each of the three rules has its own key; this is the most important sentence of the module:
//!   artifact-published  upsert by **artifact id**. Publishing the same id again is a new
//!                       version and must overwrite the same card; two versions of one id come
//!                       from two different **site instances**, so the (siteId, ordinal) key of
//!                       nodes / actors / reports cannot be used here.
//!   artifact-failed     leaves the state alone (in the main reduction, a single return). A
//!                       failure row claims no id / kind / version; there is nothing to upsert.
//!   report(artifactId)  adds one to that id's itemCount. The deduplication key goes back to
//!                       (siteId, ordinal): it is a report, and its identity is still a report's.

use serde_json::Value;
use zc_json::utf16;

use super::workflow_artifacts::{
    WORKFLOW_ARTIFACT_LIMITS, WorkflowRunArtifactKind, WorkflowRunArtifactSummary,
};
use super::workflow_runs_tables::BoundedUpsert;

/// The six member kinds of artifacts. The reduction does not validate against the schema, so it
/// brings its own closed table to read them.
fn artifact_kind(kind: &str) -> Option<WorkflowRunArtifactKind> {
    match kind {
        "file" => Some(WorkflowRunArtifactKind::File),
        "markdown" => Some(WorkflowRunArtifactKind::Markdown),
        "chart" => Some(WorkflowRunArtifactKind::Chart),
        "table" => Some(WorkflowRunArtifactKind::Table),
        "metrics" => Some(WorkflowRunArtifactKind::Metrics),
        "board" => Some(WorkflowRunArtifactKind::Board),
        _ => None,
    }
}

/// `Number.isInteger(value)` for a JSON number.
fn integer(value: Option<&Value>) -> Option<f64> {
    let number = value?.as_f64()?;
    (number.is_finite() && number.fract() == 0.0).then_some(number)
}

/// The `ArtifactVersionRecord` of an `artifact-published` payload to the **newest version
/// metadata** of the snapshot.
///
/// `versions` / `spec` / `description` / `uri` / `sourcePath` / `publishedAt` are cut: the
/// snapshot is a high-frequency state key, and its readers only need "which artifacts exist,
/// which version now, did it change". The full metadata goes through the
/// `workflowRunArtifacts` query, the bytes through `workflowRunArtifactRead`; the authority is
/// always the journal.
///
/// Without any of `id` / `kind` / `version` there is nothing to show (returns `None`, only the
/// water mark rises): a card of an unknown kind can neither pick an icon nor dispatch a
/// renderer. The other fields come along when present, and their keys are absent otherwise.
pub fn workflow_artifact_summary(value: Option<&Value>) -> Option<WorkflowRunArtifactSummary> {
    let Some(Value::Object(record)) = value else {
        return None;
    };
    let id = non_empty_string(record.get("id"))?;
    let kind = artifact_kind(&non_empty_string(record.get("kind"))?)?;
    let version = integer(record.get("version")).filter(|version| *version >= 1.0)?;
    let title = non_empty_string(record.get("title"));
    let content_type = non_empty_string(record.get("contentType"));
    let bytes = integer(record.get("bytes")).filter(|bytes| *bytes >= 0.0);
    Some(WorkflowRunArtifactSummary {
        id: utf16::slice(&id, 0, WORKFLOW_ARTIFACT_LIMITS.max_id_length as i64),
        kind,
        title: title
            .map(|title| utf16::slice(&title, 0, WORKFLOW_ARTIFACT_LIMITS.max_title_length as i64)),
        version: (version.min(WORKFLOW_ARTIFACT_LIMITS.max_versions as f64)) as u64,
        content_type: content_type.map(|content_type| utf16::slice(&content_type, 0, 128)),
        bytes: bytes.map(|bytes| bytes as u64),
        item_count: None,
        primary: (record.get("primary") == Some(&Value::Bool(true))).then_some(true),
    })
}

/// Upserts into the bounded artifact table by **artifact id**, **keeping the `itemCount` of an
/// existing entry**.
///
/// Keeping the count is the only substantial difference from `upsert_bounded_by_instance`, and
/// the reason this function exists: the record of a new version has no `itemCount` (it is
/// counted from tagged reports, not a fact of the publishing moment), and replacing the whole
/// entry would zero the count of a board that is being fed: the refresh signal drops to zero
/// and the board never fetches increments again.
///
/// The bound semantics are the same family as the other three tables: refuse new entries,
/// update existing ones as usual.
pub fn upsert_bounded_by_artifact_id(
    list: &[WorkflowRunArtifactSummary],
    entry: WorkflowRunArtifactSummary,
    limit: usize,
) -> BoundedUpsert<WorkflowRunArtifactSummary> {
    let index = list.iter().position(|item| item.id == entry.id);
    if let Some(index) = index {
        let previous_count = list[index].item_count;
        let mut next = list.to_vec();
        next[index] = WorkflowRunArtifactSummary {
            item_count: previous_count.or(entry.item_count),
            ..entry
        };
        return BoundedUpsert {
            list: next,
            truncated: false,
        };
    }
    if list.len() >= limit {
        return BoundedUpsert {
            list: list.to_vec(),
            truncated: true,
        };
    }
    let mut next = list.to_vec();
    next.push(entry);
    BoundedUpsert {
        list: next,
        truncated: false,
    }
}

/// A tagged `report` lands on an artifact: that id's `itemCount` goes up by one.
///
/// When the table has no such id the count is **ignored** (`None`; the entry still enters
/// `reports` as usual). At run time this cannot happen (the tag of `report(item, tag)` must be
/// declared as a preset artifact first, or the engine fails the run), so this is pure defense:
/// with events out of order or a damaged payload, better one count fewer than a card made out of
/// thin air with no spec that cannot render.
///
/// **The direction of the inaccuracy is deliberate.** The deduplication key (siteId, ordinal)
/// comes from the `reports` table, which refuses new entries after 64; beyond the bound a
/// replayed tagged report cannot recognize itself as a replay and counts once more. This
/// direction was chosen because the only duty of `itemCount` is to be a **refresh signal**:
/// counting once too many makes the board send one more incremental query with
/// `afterSequence` and get zero rows back, harmless; counting once too few (for example "stop
/// counting beyond the bound") would freeze the line chart at its 64th point forever, which is
/// exactly what this feature exists for. At the bound `truncated` is already set, and readers
/// know from it that `reports` and `itemCount` are approximations; the **authoritative** count
/// of the entries is in the journal, paged through `workflowRunArtifactData`.
///
/// `None` = **this key need not change**: the caller then does not write artifacts at all, so an
/// idempotent replay gives a byte-identical run object and the top-level JSON comparison returns
/// null.
pub fn count_tagged_report(
    list: Option<&[WorkflowRunArtifactSummary]>,
    artifact_id: &str,
) -> Option<Vec<WorkflowRunArtifactSummary>> {
    let list = list?;
    let index = list.iter().position(|item| item.id == artifact_id)?;
    let mut next = list.to_vec();
    next[index].item_count = Some(next[index].item_count.unwrap_or(0) + 1);
    Some(next)
}

fn non_empty_string(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn summary_upsert_and_count() {
        let summary = workflow_artifact_summary(Some(&json!({
            "id": "a", "kind": "board", "version": 99, "title": "t", "bytes": 3,
            "primary": true, "spec": {}
        })))
        .expect("summary");
        assert_eq!(summary.version, 16);
        assert_eq!(summary.primary, Some(true));
        assert!(
            workflow_artifact_summary(Some(&json!({"id": "a", "kind": "x", "version": 1})))
                .is_none()
        );
        assert!(
            workflow_artifact_summary(Some(&json!({"id": "a", "kind": "file", "version": 0})))
                .is_none()
        );
        let counted =
            count_tagged_report(Some(std::slice::from_ref(&summary)), "a").expect("counted");
        assert_eq!(counted[0].item_count, Some(1));
        assert_eq!(count_tagged_report(Some(&counted), "missing"), None);
        let republished = upsert_bounded_by_artifact_id(&counted, summary, 1);
        assert!(!republished.truncated);
        assert_eq!(republished.list[0].item_count, Some(1));
    }
}
