//! Port of `apps/zcode-cli/packages/core/src/tool/executor/workflow-published-artifacts.ts`
//! (234 lines): the one-line model-side projection of a workflow run's user-facing artifacts,
//! shared by three places: the `<artifacts>` section of the completion notification
//! (background-tasks.ts), the `artifacts[]` of the manifest payload (same file), and the
//! `<artifacts>` section of the `GetWorkflowRun` model text (handlers/get-workflow-run.ts).
//!
//! Terminology: an artifact here is an output a script published to the user through
//! `artifact.*` (a file, a piece of markdown, or a chart / table / metrics / board fed by
//! `report`). It is a different thing from `serializeWorkflowArtifact` of the neighbouring
//! workflow-artifact.ts, whose artifact is the script's top-level return value
//! (`RunSettlement.artifact`) shown to the model. Both appear in a completion notification
//! (`<result>` and `<artifacts>`), which is why the files are kept apart.
//!
//! Why the line format is written once: the three readers are the same model, and diverging
//! formats would make it think the artifacts of the notification and of `GetWorkflowRun` are two
//! different sets.
//!
//! Differences: numbers from the untrusted input are `f64` and print through
//! `zc_json::number::to_js_string`, as JavaScript template strings print them; `primary?: true`
//! is a `bool` (false = absent); `.length`, `.slice` and `.trim` are the JavaScript ones (UTF-16
//! units, the JavaScript whitespace set). The two anonymous return shapes are named
//! [`WorkflowArtifactsManifestSection`] and [`WorkflowArtifactsNotificationSection`].

use serde::Serialize;
use serde_json::Value;
use zc_json::number::to_js_string;

/// Every fact one artifact needs on the model side. The three inputs have different shapes;
/// their intersection is this one structure.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PublishedArtifactSummary {
    /// The artifact id.
    pub id: String,
    /// The artifact kind.
    pub kind: String,
    /// The latest version.
    pub version: f64,
    /// The title.
    pub title: Option<String>,
    /// The content type.
    pub content_type: Option<String>,
    /// Bytes of the latest version of a content artifact (file / markdown). Preset boards have
    /// no bytes.
    pub bytes: Option<f64>,
    /// How many `report` items a preset board received (its data volume). Always 0 for content
    /// artifacts.
    pub item_count: Option<f64>,
    /// The run's deliverable: the list leads with it and its line is marked `primary`.
    pub primary: bool,
    /// Only the deliverable's sentence goes into the manifest: the completion card draws it as a
    /// line with text.
    pub description: Option<String>,
}

/// The bound of the deliverable's `description` in the manifest
/// (`ARTIFACT_CAPS.maxDescriptionLength`, the same value as shared's zod).
const WORKFLOW_ARTIFACT_DESCRIPTION_MAX_CHARS: usize = 500;

/// The deliverable first, the rest in their original order (a stable sort). All three lists pass
/// through this before they are cut, so the bound never cuts the deliverable. The port's
/// `artifactsOf` already sorted; sorting again covers the snapshot and notification path (they
/// read the projection's order).
fn primary_first(artifacts: &[PublishedArtifactSummary]) -> Vec<PublishedArtifactSummary> {
    let mut sorted = artifacts.to_vec();
    sorted.sort_by_key(|artifact| !artifact.primary);
    sorted
}

/// How many lines the `<artifacts>` section of a completion notification lists at most. The
/// payload bound (at most 8) and the line count are deliberately the same value.
pub const WORKFLOW_ARTIFACTS_NOTIFICATION_MAX_LINES: usize = 8;
/// The bound of `GetWorkflowRun`'s `<artifacts>` section (32 = the per-run cap of
/// `ARTIFACT_CAPS`).
pub const WORKFLOW_ARTIFACTS_INTROSPECTION_MAX_LINES: usize = 32;
/// The bound of a title in the manifest payload (`ARTIFACT_CAPS.maxTitleLength`, the same value
/// as shared's zod).
const WORKFLOW_ARTIFACT_TITLE_MAX_CHARS: i64 = 120;
/// The bound of an id (`ARTIFACT_CAPS.maxIdLength`, the same value as shared's zod).
const WORKFLOW_ARTIFACT_ID_MAX_CHARS: usize = 64;
/// The bound of a content type (the same value as shared's zod; no valid MIME is this long).
const WORKFLOW_ARTIFACT_CONTENT_TYPE_MAX_CHARS: usize = 255;

/// The four members of the preset boards: they have no bytes, their data volume is the number of
/// `report` items.
const PRESET_ARTIFACT_KINDS: [&str; 4] = ["chart", "table", "metrics", "board"];

fn js_trim(value: &str) -> &str {
    value.trim_matches(zc_json::number::is_js_whitespace)
}

/// `formatPublishedArtifactLine`: one artifact as one line,
/// `- {id} ({kind}, v{version}, {contentType}, {bytes} bytes): {title}`.
///
/// Absent parts are left out whole instead of leaving an empty slot (`(file, v2, , : )` reads
/// like broken data). Preset boards show `{n} items` instead of bytes: the "size" of a chart is
/// how many points it has. An absent `title` drops the colon too (the facade's default title is
/// the id, repeating it carries nothing).
///
/// Deliberately no `uri`: the model cannot read the tool-artifact store. For the content it goes
/// through `GetWorkflowRun`, or lets a subagent read the original path in the workspace.
pub fn format_published_artifact_line(artifact: &PublishedArtifactSummary) -> String {
    // `primary` follows the kind: `- report (markdown, primary, v2, ...)`; the model learns from
    // it which one to hand to the user first.
    let mut parts: Vec<String> = if artifact.primary {
        vec![artifact.kind.clone(), "primary".to_string()]
    } else {
        vec![artifact.kind.clone()]
    };
    parts.push(format!("v{}", to_js_string(artifact.version)));
    if let Some(content_type) = &artifact.content_type
        && !content_type.is_empty()
    {
        parts.push(content_type.clone());
    }
    if PRESET_ARTIFACT_KINDS.contains(&artifact.kind.as_str()) {
        if let Some(item_count) = artifact.item_count {
            let plural = if item_count == 1.0 { "" } else { "s" };
            parts.push(format!("{} item{plural}", to_js_string(item_count)));
        }
    } else if let Some(bytes) = artifact.bytes {
        parts.push(format!("{} bytes", to_js_string(bytes)));
    }
    let head = format!("- {} ({})", artifact.id, parts.join(", "));
    match artifact.title.as_deref().map(js_trim) {
        None | Some("") => head,
        Some(title) => format!("{head}: {title}"),
    }
}

/// The three facts of an `<artifacts count shown>` section, the same shape as the `<reports>`
/// section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkflowArtifactsNotificationSection {
    /// The real total count (not the number of listed lines).
    pub count: usize,
    /// The number of listed lines; less than `count` means the list is partial.
    pub shown: usize,
    /// The lines.
    pub preview: String,
}

/// `buildWorkflowArtifactsNotificationSection`: an artifact list as the `<artifacts>` section
/// of a completion notification or of `GetWorkflowRun`.
///
/// The same rule as `<reports>`: `count` is always the real total, and `count != shown` is the
/// signal that the list is partial and the whole is reachable through the run id. No artifacts
/// return `None`, and the caller leaves the whole section out (no empty `<artifacts>`).
pub fn build_workflow_artifacts_notification_section(
    artifacts: Option<&[PublishedArtifactSummary]>,
    max_lines: usize,
) -> Option<WorkflowArtifactsNotificationSection> {
    let artifacts = artifacts.filter(|artifacts| !artifacts.is_empty())?;
    let lines: Vec<String> = primary_first(artifacts)
        .iter()
        .take(max_lines)
        .map(format_published_artifact_line)
        .collect();
    Some(WorkflowArtifactsNotificationSection {
        count: artifacts.len(),
        shown: lines.len(),
        preview: lines.join("\n"),
    })
}

/// One entry of the manifest payload (`WorkflowNotificationMeta.artifacts`); shared's zod holds
/// the same bounds.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowArtifactManifestEntry {
    /// The artifact id.
    pub id: String,
    /// One of `file`, `markdown`, `chart`, `table`, `metrics`, `board`.
    pub kind: &'static str,
    /// The title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The version (always a positive integer here; printed as JavaScript prints it).
    #[serde(with = "zc_contracts::events::session_events::js_number")]
    pub version: f64,
    /// The content type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// The deliverable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub primary: Option<bool>,
    /// Only on the `primary` entry (the completion card's deliverable line reads it; the other
    /// chips have no room and no need).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// What [`build_workflow_artifacts_manifest_section`] returns.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowArtifactsManifestSection {
    /// The entries.
    pub artifacts: Vec<WorkflowArtifactManifestEntry>,
    /// Whether fewer entries were drawn than there are artifacts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artifacts_truncated: Option<bool>,
}

/// `buildWorkflowArtifactsManifestSection`: the manifest payload's `artifacts` and
/// `artifactsTruncated`.
///
/// The same source as the section above in another form: the GUI renders each entry as a chip
/// (icon plus shortened title), so the payload carries structured fields instead of a finished
/// line; `bytes` / `itemCount` deliberately stay out (no room on a chip; the side panel shows
/// everything). Truncation happens before construction: the payload travels with the turnHeader
/// row through the protocol, and an oversized one would make zod reject the whole row when it is
/// stored.
///
/// An entry whose `kind` is not one of the six literals is dropped whole (no guessing, no
/// normalising): an unknown kind has no icon on the GUI, and letting it through would make zod
/// reject the whole payload, taking the other chips with it.
///
/// No artifacts return `None`, and the caller leaves both fields out.
pub fn build_workflow_artifacts_manifest_section(
    artifacts: Option<&[PublishedArtifactSummary]>,
) -> Option<WorkflowArtifactsManifestSection> {
    let artifacts = artifacts.filter(|artifacts| !artifacts.is_empty())?;
    let mut entries: Vec<WorkflowArtifactManifestEntry> = Vec::new();
    // The deliverable enters the list first: the bound of 8 never cuts it.
    for artifact in primary_first(artifacts) {
        if entries.len() >= WORKFLOW_ARTIFACTS_NOTIFICATION_MAX_LINES {
            break;
        }
        let kind = manifest_artifact_kind(&artifact.kind);
        // The id is the chip's identity key; shortening it would invent an artifact that does
        // not exist, so an oversized one drops the whole entry, like an unknown kind. Both follow
        // "one bad line must not take the other chips with it": letting it through makes zod
        // reject the whole payload.
        let Some(kind) = kind else { continue };
        if artifact.id.is_empty() {
            continue;
        }
        if zc_json::utf16::len(&artifact.id) > WORKFLOW_ARTIFACT_ID_MAX_CHARS {
            continue;
        }
        // The version is one of the chip's locating keys and shared's zod wants a positive
        // integer; a non-positive or fractional one drops the whole entry as well.
        if artifact.version.fract() != 0.0
            || !artifact.version.is_finite()
            || artifact.version < 1.0
        {
            continue;
        }
        let title = artifact.title.as_deref().map(js_trim);
        // The content type is only decoration on the chip: an oversized one drops this key, not
        // the entry.
        let content_type = artifact.content_type.clone().filter(|content_type| {
            zc_json::utf16::len(content_type) <= WORKFLOW_ARTIFACT_CONTENT_TYPE_MAX_CHARS
        });
        let description = if artifact.primary {
            artifact.description.as_deref().map(js_trim)
        } else {
            None
        };
        entries.push(WorkflowArtifactManifestEntry {
            id: artifact.id.clone(),
            kind,
            title: match title {
                None | Some("") => None,
                Some(title) => Some(zc_json::utf16::slice(
                    title,
                    0,
                    WORKFLOW_ARTIFACT_TITLE_MAX_CHARS,
                )),
            },
            version: artifact.version,
            content_type,
            primary: artifact.primary.then_some(true),
            description: match description {
                None | Some("") => None,
                Some(description) => Some(zc_json::utf16::slice(
                    description,
                    0,
                    WORKFLOW_ARTIFACT_DESCRIPTION_MAX_CHARS as i64,
                )),
            },
        });
    }
    if entries.is_empty() {
        return None;
    }
    // Honest truncation: what the bound cut and what the kind filter dropped both count as "more
    // that was not drawn", so the test is "fewer drawn than the total", not "the bound was hit".
    let truncated = entries.len() < artifacts.len();
    Some(WorkflowArtifactsManifestSection {
        artifacts: entries,
        artifacts_truncated: truncated.then_some(true),
    })
}

const MANIFEST_ARTIFACT_KINDS: [&str; 6] =
    ["file", "markdown", "chart", "table", "metrics", "board"];

fn manifest_artifact_kind(kind: &str) -> Option<&'static str> {
    MANIFEST_ARTIFACT_KINDS
        .iter()
        .find(|known| **known == kind)
        .copied()
}

/// `toPublishedArtifactSummaries`: the artifacts of a snapshot or port detail as this module's
/// input shape. `bytes` lives only on the version items (the port's top level deliberately
/// leaves it out), so it is taken from the latest version, the one the list describes.
///
/// The shape is still checked defensively: the input crosses packages (a port implementation,
/// or a row restored cold), and one bad entry must not make the whole section vanish. Entries of
/// the wrong shape are skipped.
pub fn to_published_artifact_summaries(value: &Value) -> Option<Vec<PublishedArtifactSummary>> {
    let entries = value.as_array().filter(|entries| !entries.is_empty())?;
    let mut summaries: Vec<PublishedArtifactSummary> = Vec::new();
    for entry in entries {
        let Some(record) = entry.as_object() else {
            continue;
        };
        let id = record.get("id").and_then(Value::as_str);
        let kind = record.get("kind").and_then(Value::as_str);
        let version = record.get("version").and_then(Value::as_f64);
        let (Some(id), Some(kind), Some(version)) = (id, kind, version) else {
            continue;
        };
        let latest = record
            .get("versions")
            .and_then(Value::as_array)
            .and_then(|versions| versions.last());
        let bytes = latest
            .and_then(Value::as_object)
            .and_then(|latest| latest.get("bytes"))
            .and_then(Value::as_f64);
        summaries.push(PublishedArtifactSummary {
            id: id.to_string(),
            kind: kind.to_string(),
            version,
            title: record
                .get("title")
                .and_then(Value::as_str)
                .map(str::to_string),
            content_type: record
                .get("contentType")
                .and_then(Value::as_str)
                .map(str::to_string),
            bytes,
            item_count: record.get("itemCount").and_then(Value::as_f64),
            primary: record.get("primary") == Some(&Value::Bool(true)),
            description: record
                .get("description")
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    if summaries.is_empty() {
        None
    } else {
        Some(summaries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // Every expected value below was printed by the original (lanes/t7/batch1_probe.ts).

    fn summary(id: &str, kind: &str, version: f64) -> PublishedArtifactSummary {
        PublishedArtifactSummary {
            id: id.to_string(),
            kind: kind.to_string(),
            version,
            ..PublishedArtifactSummary::default()
        }
    }

    fn probe_artifacts() -> Vec<PublishedArtifactSummary> {
        vec![
            PublishedArtifactSummary {
                content_type: Some("text/plain".to_string()),
                bytes: Some(120.0),
                title: Some(" Notes ".to_string()),
                ..summary("a1", "file", 2.0)
            },
            PublishedArtifactSummary {
                item_count: Some(1.0),
                ..summary("c1", "chart", 1.0)
            },
            PublishedArtifactSummary {
                item_count: Some(4.0),
                title: Some("   ".to_string()),
                ..summary("t1", "table", 3.0)
            },
            PublishedArtifactSummary {
                primary: true,
                description: Some(" the report ".to_string()),
                content_type: Some(String::new()),
                ..summary("r1", "markdown", 1.0)
            },
            summary("w1", "weird", 1.0),
            summary(&"x".repeat(65), "file", 1.0),
            summary("v0", "board", 0.0),
            summary("f2", "file", 1.5),
            PublishedArtifactSummary {
                content_type: Some("m".repeat(256)),
                title: Some("T".repeat(130)),
                ..summary("ct", "file", 1.0)
            },
        ]
    }

    #[test]
    fn lines_leave_absent_parts_out() {
        let artifacts = probe_artifacts();
        let expected = [
            "- a1 (file, v2, text/plain, 120 bytes): Notes".to_string(),
            "- c1 (chart, v1, 1 item)".to_string(),
            "- t1 (table, v3, 4 items)".to_string(),
            "- r1 (markdown, primary, v1)".to_string(),
            "- w1 (weird, v1)".to_string(),
            format!("- {} (file, v1)", "x".repeat(65)),
            "- v0 (board, v0)".to_string(),
            "- f2 (file, v1.5)".to_string(),
            format!("- ct (file, v1, {}): {}", "m".repeat(256), "T".repeat(130)),
        ];
        for (artifact, line) in artifacts.iter().zip(expected) {
            assert_eq!(format_published_artifact_line(artifact), line);
        }
    }

    #[test]
    fn the_notification_section_leads_with_the_deliverable() {
        let artifacts = probe_artifacts();
        assert_eq!(
            build_workflow_artifacts_notification_section(Some(&artifacts), 3),
            Some(WorkflowArtifactsNotificationSection {
                count: 9,
                shown: 3,
                preview: "- r1 (markdown, primary, v1)\n- a1 (file, v2, text/plain, 120 bytes): \
                          Notes\n- c1 (chart, v1, 1 item)"
                    .to_string(),
            })
        );
        assert_eq!(
            build_workflow_artifacts_notification_section(Some(&[]), 3),
            None
        );
        assert_eq!(build_workflow_artifacts_notification_section(None, 3), None);
    }

    #[test]
    fn the_manifest_drops_bad_entries_and_says_it_is_partial() {
        let artifacts = probe_artifacts();
        let section = build_workflow_artifacts_manifest_section(Some(&artifacts));
        let expected = json!({"artifacts":[
            {"id":"r1","kind":"markdown","version":1,"contentType":"","primary":true,
             "description":"the report"},
            {"id":"a1","kind":"file","title":"Notes","version":2,"contentType":"text/plain"},
            {"id":"c1","kind":"chart","version":1},
            {"id":"t1","kind":"table","version":3},
            {"id":"ct","kind":"file","title":"T".repeat(120),"version":1}
        ],"artifactsTruncated":true});
        let actual = serde_json::to_value(&section).expect("the section serializes");
        assert_eq!(
            zc_json::stringify::to_string(&actual),
            zc_json::stringify::to_string(&expected)
        );
        assert_eq!(
            build_workflow_artifacts_manifest_section(Some(&artifacts[4..5])),
            None
        );
        let one = serde_json::to_value(build_workflow_artifacts_manifest_section(Some(
            &artifacts[0..1],
        )))
        .expect("the section serializes");
        assert_eq!(
            zc_json::stringify::to_string(&one),
            "{\"artifacts\":[{\"id\":\"a1\",\"kind\":\"file\",\"title\":\"Notes\",\"version\":2,\
             \"contentType\":\"text/plain\"}]}"
        );
    }

    #[test]
    fn summaries_skip_malformed_entries_and_read_the_latest_version() {
        let summaries = to_published_artifact_summaries(&json!([
            {"id": "a", "kind": "file", "version": 1, "title": "A",
             "versions": [{"bytes": 1}, {"bytes": 99}], "primary": true},
            {"id": "b", "kind": "chart", "version": 2, "itemCount": 7, "contentType": "x/y",
             "description": "d"},
            null,
            "nope",
            {"id": "c", "kind": "file"},
            {"id": "d", "kind": "file", "version": 1, "versions": [null], "primary": "yes"}
        ]));
        assert_eq!(
            summaries,
            Some(vec![
                PublishedArtifactSummary {
                    title: Some("A".to_string()),
                    bytes: Some(99.0),
                    primary: true,
                    ..summary("a", "file", 1.0)
                },
                PublishedArtifactSummary {
                    content_type: Some("x/y".to_string()),
                    item_count: Some(7.0),
                    description: Some("d".to_string()),
                    ..summary("b", "chart", 2.0)
                },
                summary("d", "file", 1.0),
            ])
        );
        assert_eq!(to_published_artifact_summaries(&json!([null])), None);
        assert_eq!(to_published_artifact_summaries(&json!({})), None);
    }
}
